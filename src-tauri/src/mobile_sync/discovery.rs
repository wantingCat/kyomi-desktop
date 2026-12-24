use super::{probe_kyomi_mobile, MobileStatus};
use futures_util::{stream, StreamExt};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const SERVICE: &str = "_kyomi._tcp.local.";

fn advertised_urls(info: &ServiceInfo) -> Vec<String> {
    if !info.get_type().eq_ignore_ascii_case(SERVICE) || info.get_port() == 0 {
        return vec![];
    }
    info.get_addresses_v4()
        .into_iter()
        .filter(|ip| ip.is_private() || ip.is_link_local())
        .map(|ip| format!("http://{ip}:{}", info.get_port()))
        .collect()
}

// Called on a blocking worker alongside UDP discovery. Multicast may be
// unavailable, so always leave the cached URLs and direct HTTP fallback usable.
pub(super) fn bonjour_urls() -> Vec<String> {
    let Ok(daemon) = ServiceDaemon::new() else {
        return vec![];
    };
    let mut urls = Vec::new();
    if let Ok(events) = daemon.browse(SERVICE) {
        let deadline = Instant::now() + Duration::from_millis(900);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(remaining) {
                Ok(ServiceEvent::ServiceResolved(info)) => urls.extend(advertised_urls(&info)),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.stop_browse(SERVICE);
    }
    let _ = daemon.shutdown();
    urls
}

pub(super) fn fallback_urls(ip: Ipv4Addr, port: u16, tried: &mut HashSet<String>) -> Vec<String> {
    let [a, b, c, me] = ip.octets();
    (1u8..=254)
        .filter(|host| *host != me)
        .map(|host| format!("http://{a}.{b}.{c}.{host}:{port}"))
        .filter(|url| tried.insert(url.clone()))
        .collect()
}

// Network completion order must not decide which phone receives a transfer.
async fn verified_devices(urls: Vec<String>) -> Vec<MobileStatus> {
    let mut verified: Vec<_> = stream::iter(urls.into_iter().enumerate())
        .map(|(rank, url)| async move { probe_kyomi_mobile(&url).await.map(|d| (rank, d)) })
        .buffer_unordered(48)
        .filter_map(|device| async move { device })
        .collect()
        .await;
    verified.sort_by_key(|(rank, _)| *rank);
    verified.into_iter().map(|(_, device)| device).collect()
}

// A single-device lookup stops at the first successful group. The picker
// receives verified groups as they arrive while the remaining ports are checked.
pub type Updates<'a> = &'a (dyn Fn(&[MobileStatus]) + Sync);

pub(super) async fn resolve(
    known: Vec<String>,
    udp: impl std::future::Future<Output = Vec<String>>,
    bonjour: impl std::future::Future<Output = Vec<String>>,
    updates: Option<Updates<'_>>,
    ports: &[u16],
    mut fallback: impl FnMut(u16, &mut HashSet<String>) -> Vec<String>,
) -> Vec<MobileStatus> {
    let mut tried = HashSet::new();
    let mut candidates = |urls: Vec<String>| {
        urls.into_iter()
            .filter_map(|url| super::normalize_mobile_url(&url))
            .filter(|url| tried.insert(url.clone()))
            .collect::<Vec<_>>()
    };

    // Both discovery workers are already listening while known hosts are probed.
    let mut found = verified_devices(candidates(known)).await;
    if !found.is_empty() {
        let Some(send) = updates else { return found };
        send(&found);
    }
    let mut broadcast = candidates(udp.await);
    broadcast.sort();
    let extra = verified_devices(broadcast).await;
    if !extra.is_empty() {
        found.extend(extra);
        let Some(send) = updates else { return found };
        send(&found);
    }
    let mut advertised = candidates(bonjour.await);
    advertised.sort();
    let extra = verified_devices(advertised).await;
    if !extra.is_empty() {
        found.extend(extra);
        let Some(send) = updates else { return found };
        send(&found);
    }
    // A broadcast-capable phone says nothing about its peers. The full
    // picker also probes silent devices. Quick lookup stops at the first hit.
    if updates.is_some() || found.is_empty() {
        for &port in ports {
            let extra = verified_devices(fallback(port, &mut tried)).await;
            if !extra.is_empty() {
                found.extend(extra);
                let Some(send) = updates else { break };
                send(&found);
            }
        }
    }
    found
}

#[test]
fn bonjour_keeps_dynamic_port_and_only_local_kyomi_addresses() {
    let service = |ty| {
        ServiceInfo::new(
            ty,
            "Phone",
            "phone.local.",
            "192.168.1.17,127.0.0.1,203.0.113.7",
            50123,
            None,
        )
        .unwrap()
    };
    assert_eq!(
        advertised_urls(&service(SERVICE)),
        ["http://192.168.1.17:50123"]
    );
    assert!(advertised_urls(&service("_other._tcp.local.")).is_empty());
}

#[test]
fn fallback_probes_one_port_at_a_time_and_skips_prior_candidates() {
    let mut tried = HashSet::from(["http://192.168.0.7:8080".into()]);
    let ip = Ipv4Addr::new(192, 168, 0, 2);
    let first = fallback_urls(ip, 8080, &mut tried);
    assert_eq!(first.len(), 252);
    assert!(first.iter().all(|url| url.ends_with(":8080")));
    assert!(fallback_urls(ip, 8080, &mut tried).is_empty());
    assert_eq!(fallback_urls(ip, 8088, &mut tried).len(), 253);
}
