//! SSRF-hardened public HTTP byte fetcher with per-hop DNS validation and size caps.

use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, COOKIE, LOCATION, PROXY_AUTHORIZATION,
    USER_AGENT,
};
use reqwest::redirect::Policy;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

const DEFAULT_UA: &str = concat!(
    "Kyomi/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/wantingCat/kyomi-desktop)"
);

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            if v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || octets[0] == 0
                || (octets[0] == 100 && (octets[1] & 0xC0) == 64)
                || (octets[0] == 192 && octets[1] == 0 && (octets[2] == 0 || octets[2] == 2))
                || (octets[0] == 198 && (octets[1] & 0xFE) == 18)
                || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
                || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
                || octets[0] >= 240
            {
                return false;
            }
            true
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return false;
            }
            let segs = v6.segments();
            if segs[0..6] == [0, 0, 0, 0, 0, 0] {
                let v4 = Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    segs[6] as u8,
                    (segs[7] >> 8) as u8,
                    segs[7] as u8,
                );
                return is_public_ip(IpAddr::V4(v4));
            }
            if (segs[0] & 0xfe00) == 0xfc00 || (segs[0] & 0xffc0) == 0xfe80 {
                return false;
            }
            if segs[0] == 0x0064 && segs[1] == 0xff9b {
                return false;
            }
            if segs[0] == 0x2002 {
                return false;
            }
            if segs[0] == 0x2001 && segs[1] == 0x0000 {
                return false;
            }
            if segs[0] == 0x2001
                && (segs[1] == 0x0002
                    || segs[1] == 0x0db8
                    || (segs[1] & 0xfff0) == 0x0010
                    || (segs[1] & 0xfff0) == 0x0020)
            {
                return false;
            }
            true
        }
    }
}

pub fn is_safe_redirect_url(url: &reqwest::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(raw_host) = url.host_str() else {
        return false;
    };
    let unbracketed = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host)
        .trim();
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    let low = unbracketed.trim_end_matches('.').to_ascii_lowercase();
    if low.is_empty()
        || low == "localhost"
        || low.ends_with(".localhost")
        || low.ends_with(".local")
        || low.ends_with(".internal")
        || low.bytes().all(|b| b.is_ascii_digit())
        || low.starts_with("0x")
    {
        return false;
    }
    true
}

pub async fn validate_and_resolve_public_url(
    raw: &str,
) -> std::result::Result<(reqwest::Url, Option<String>, Vec<SocketAddr>), String> {
    let mut parsed =
        reqwest::Url::parse(raw.trim()).map_err(|e| format!("Invalid HTTP(S) URL: {e}"))?;
    if !is_safe_redirect_url(&parsed) {
        return Err("Blocked HTTP request to local, private, or reserved address".to_string());
    }
    let raw_host = parsed
        .host_str()
        .ok_or_else(|| "URL is missing a host".to_string())?
        .to_string();
    let unbracketed = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&raw_host)
        .trim();
    let port = parsed.port_or_known_default().unwrap_or(80);

    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err("Blocked HTTP request to non-public IP address".to_string());
        }
        return Ok((parsed, None, vec![SocketAddr::new(ip, port)]));
    }

    let clean_domain = unbracketed.trim_end_matches('.').to_string();
    if clean_domain.is_empty() {
        return Err("URL has empty domain".to_string());
    }
    if unbracketed.ends_with('.') {
        let _ = parsed.set_host(Some(&clean_domain));
    }

    let addrs: Vec<SocketAddr> = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((clean_domain.as_str(), port)),
    )
    .await
    .map_err(|_| "DNS lookup timed out".to_string())?
    .map_err(|e| format!("DNS resolution failed: {e}"))?
    .collect();

    if addrs.is_empty() {
        return Err("DNS resolution returned no addresses".to_string());
    }
    if !addrs.iter().all(|sa| is_public_ip(sa.ip())) {
        return Err("Blocked HTTP request resolving to non-public IP address".to_string());
    }

    Ok((parsed, Some(clean_domain), addrs))
}

fn same_origin(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

fn build_pinned_http_client(
    domain_opt: Option<&str>,
    addrs: &[SocketAddr],
    connect_timeout: Duration,
) -> std::result::Result<reqwest::Client, String> {
    if domain_opt.is_none() && connect_timeout == Duration::from_secs(10) {
        static LITERAL_IP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
        return Ok(LITERAL_IP_CLIENT
            .get_or_init(|| {
                reqwest::Client::builder()
                    .redirect(Policy::none())
                    .connect_timeout(Duration::from_secs(10))
                    .tcp_nodelay(true)
                    .build()
                    .expect("pinned literal IP client")
            })
            .clone());
    }
    let mut builder = reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(connect_timeout)
        .tcp_nodelay(true);
    if let Some(domain) = domain_opt {
        builder = builder.resolve_to_addrs(domain, addrs);
    }
    builder
        .build()
        .map_err(|e| format!("Failed to build pinned HTTP client: {}", e.without_url()))
}

pub async fn fetch_public_bytes_limited(
    url: &str,
    headers: &[(String, String)],
    max_bytes: usize,
    timeout_secs: u64,
) -> std::result::Result<Vec<u8>, String> {
    let mut current_url = url.trim().to_string();
    let effective_timeout = Duration::from_secs(timeout_secs.clamp(2, 120));

    let mut hdr_map = HeaderMap::new();
    let mut has_ua = false;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(k.trim().as_bytes()),
            HeaderValue::from_str(v),
        ) {
            hdr_map.insert(hn, hv);
        }
    }
    if !has_ua {
        hdr_map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
    }

    for hop in 0..=8 {
        let (hop_url, domain_opt, addrs) = validate_and_resolve_public_url(&current_url).await?;
        let client = build_pinned_http_client(
            domain_opt.as_deref(),
            &addrs,
            Duration::from_secs(10),
        )?;
        let mut resp = client
            .get(hop_url.clone())
            .headers(hdr_map.clone())
            .timeout(effective_timeout)
            .send()
            .await
            .map_err(|e| format!("HTTP request failed: {}", e.without_url()))?;

        if matches!(resp.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = resp.headers().get(LOCATION) {
                if hop >= 8 {
                    return Err("Too many HTTP redirects".to_string());
                }
                let loc_str = loc
                    .to_str()
                    .map_err(|_| "Invalid redirect Location header".to_string())?;
                let next_url = hop_url
                    .join(loc_str)
                    .map_err(|e| format!("Invalid redirect URL: {e}"))?;
                if !same_origin(&hop_url, &next_url) {
                    hdr_map.remove(AUTHORIZATION);
                    hdr_map.remove(PROXY_AUTHORIZATION);
                    hdr_map.remove(COOKIE);
                }
                current_url = next_url.to_string();
                continue;
            }
        }

        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        if let Some(cl) = resp.content_length() {
            if cl > max_bytes as u64 {
                return Err(format!(
                    "Response exceeds maximum size limit ({cl} > {max_bytes} bytes)"
                ));
            }
        }

        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Failed reading response body: {}", e.without_url()))?
        {
            if body.len().saturating_add(chunk.len()) > max_bytes {
                return Err(format!("Response exceeds maximum size limit ({max_bytes} bytes)"));
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(body);
    }

    Err("Too many HTTP redirects".to_string())
}
