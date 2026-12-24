use super::*;

// Search, direct downloads and one-file archives must all agree about the
// target. A genuinely unnumbered file can still be selected manually.
#[derive(Default)]
pub(in crate::subtitles) struct SeriesIdentity {
    titles: Vec<String>,
    standalone: bool,
    targets: Vec<KnownEpisodeTarget>,
    offset: i64,
}

impl SeriesIdentity {
    pub(in crate::subtitles) fn load(conn: &Connection, id: i64) -> Result<Self> {
        let (titles, standalone) = conn.query_row(
            "SELECT title_romaji, title_english, title_native, format FROM media WHERE anilist_id = ?1",
            [id], |r| {
                let names = [r.get::<_,Option<String>>(0)?,r.get(1)?,r.get(2)?];
                let format = r.get::<_,Option<String>>(3)?;
                Ok((names.into_iter().flatten().collect(),matches!(format.as_deref(),Some("OVA"|"SPECIAL"))))
            }).optional()?.unwrap_or_default();
        let (mut targets, mut offset, _) = load_series_targets(conn, id)?;
        // Include metadata for streaming episodes with no local video.
        let owned: HashSet<_> = targets.iter().map(|t| t.ep_key.clone()).collect();
        for (ep_key, tvdb_season, tvdb_episode, absolute_number, special) in
            db::episode_index(conn, id)?
        {
            if special || owned.contains(&ep_key) {
                continue;
            }
            if let Ok(number) = ep_key.parse::<i64>() {
                targets.push(KnownEpisodeTarget {
                    ep_key,
                    number,
                    tvdb_season,
                    tvdb_episode,
                    absolute_number,
                    video_path: String::new(),
                });
            }
        }
        if offset == 0 {
            offset = targets
                .iter()
                .filter_map(|t| t.absolute_number.map(|abs| abs - t.number))
                .filter(|&off| off > 0)
                .min()
                .unwrap_or(0);
        }
        Ok(Self {
            titles,
            standalone,
            targets,
            offset,
        })
    }

    #[cfg(test)]
    pub(super) fn for_test(titles: &[String], season: Option<i64>, standalone: bool) -> Self {
        let targets = season
            .into_iter()
            .map(|season| KnownEpisodeTarget {
                ep_key: "1".into(),
                number: 1,
                tvdb_season: Some(season),
                tvdb_episode: Some(1),
                absolute_number: None,
                video_path: String::new(),
            })
            .collect();
        Self {
            titles: titles.to_vec(),
            standalone,
            targets,
            offset: 0,
        }
    }

    pub(in crate::subtitles) fn accepts(&self, stem: &str, requested: &str) -> bool {
        self.key(stem).is_none_or(|key| key == requested)
    }

    pub(super) fn key(&self, stem: &str) -> Option<String> {
        let lower = stem.to_lowercase();
        let stem = self
            .titles
            .iter()
            .filter_map(|title| {
                let stripped = lower.strip_prefix(&title.to_lowercase())?;
                (!stripped.starts_with(char::is_alphanumeric)).then_some(stripped)
            })
            .min_by_key(|s| s.len())
            .unwrap_or(&lower);

        if let Some(marker) = matching::bonus_marker(stem) {
            let value = marker.parse::<f64>().ok().map(|n| n.to_string());
            if self.standalone {
                return value.or_else(|| {
                    extract_sub_episode(&strip_tag(stem))
                        .1
                        .map(|n| n.to_string())
                });
            }
            return Some(format!("S{}", value.unwrap_or_default()));
        }

        let (season, episode) = extract_sub_episode(stem);
        if let Some(n) = episode {
            if let Ok((target, _)) = resolve_episode_target(season, n, &self.targets, self.offset) {
                return Some(target.ep_key.clone());
            }
            if let Some(season) = season {
                if season == 0 {
                    return Some(format!("S{n}"));
                }
                if self.targets.iter().any(|t| {
                    t.tvdb_season == Some(season) && t.tvdb_episode == Some(n)
                }) || self.season_conflicts(season, Some(n))
                {
                    return Some(format!("S{season:02}E{n:02}"));
                }
            }
            let local = if self.offset > 0 && n > self.offset {
                n - self.offset
            } else {
                n
            };
            return Some(local.to_string());
        }

        if let Some((season, ep)) = extract_prefixed_fractional(stem) {
            return Some(self.format_fractional_key(season, &ep));
        }

        static SPECIAL: OnceLock<Regex> = OnceLock::new();
        if let Some(c) = SPECIAL
            .get_or_init(|| {
                Regex::new(
                    r"(?i)(?:^|[\s._\-\[(])s[\s._-]*0*(\d{1,3})(?:v\d+)?(?:$|[\s._\-\[\]()])",
                )
                .unwrap()
            })
            .captures(stem)
        {
            return Some(format!("S{}", &c[1]));
        }
        if let Some(ep) = extract_bare_fractional(stem) {
            return Some(ep);
        }
        static DOTTED: OnceLock<Regex> = OnceLock::new();
        let dotted = DOTTED
            .get_or_init(|| Regex::new(r"(?i)^[._](\d{1,4})(?:v\d+)?(?:[._\s\[(]|$)").unwrap());
        for (start, delim) in stem.match_indices(['.', '_']) {
            if delim == "." && is_decimal_dot(stem, start) {
                continue;
            }
            if let Some(c) = dotted.captures(&stem[start..]) {
                let after = &stem[start + c.get(1).unwrap().end()..];
                if has_decimal_tail(after) {
                    continue;
                }
                let n = c[1].parse::<i64>().ok()?;
                if !matches!(
                    n,
                    264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160 | 1970..=2099
                ) {
                    return Some(n.to_string());
                }
            }
        }
        None
    }

    fn season_conflicts(&self, season: i64, episode: Option<i64>) -> bool {
        let has_known_season = self.targets.iter().any(|t| t.tvdb_season.is_some());
        if has_known_season && !self.targets.iter().any(|t| t.tvdb_season == Some(season)) {
            return true;
        }
        if let Some(n) = episode {
            let rel = (self.offset > 0 && n > self.offset).then_some(n - self.offset);
            if self.targets.iter().any(|t| {
                t.tvdb_season.is_some_and(|s| s != season)
                    && (t.number == n || t.absolute_number == Some(n) || rel == Some(t.number))
            }) {
                return true;
            }
        }
        false
    }

    fn format_fractional_key(&self, season: Option<i64>, ep: &str) -> String {
        if let Some(season) = season {
            if season == 0 {
                return format!("S{ep}");
            }
            if self.season_conflicts(season, None) {
                return format!("S{season:02}E{ep}");
            }
        }
        ep.to_string()
    }
}

fn parse_fractional_value(raw: &str) -> Option<String> {
    let n = raw.parse::<f64>().ok()?;
    if !n.is_finite() || n.fract() == 0.0 {
        return None;
    }
    Some(n.to_string())
}

fn extract_prefixed_fractional(stem: &str) -> Option<(Option<i64>, String)> {
    static RE_SXXEXX_FRAC: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = RE_SXXEXX_FRAC
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:^|[\s._\-\[\(])s(\d{1,2})[\s._\-]*e0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])",
            )
            .unwrap()
        })
        .captures(stem)
    {
        if let (Ok(s), Some(ep)) = (c[1].parse::<i64>(), parse_fractional_value(&c[2])) {
            return Some((Some(s), ep));
        }
    }

    static RE_NXN_FRAC: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = RE_NXN_FRAC
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:^|[\s._\-\[\(])(\d{1,2})x0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])",
            )
            .unwrap()
        })
        .captures(stem)
    {
        if let (Ok(s), Some(ep)) = (c[1].parse::<i64>(), parse_fractional_value(&c[2])) {
            return Some((Some(s), ep));
        }
    }

    static RE_EP_FRAC: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = RE_EP_FRAC
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:^|[\s._\-\[\(])(?:episode|ep|e)\.?\s*0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])",
            )
            .unwrap()
        })
        .captures(stem)
    {
        if let Some(ep) = parse_fractional_value(&c[1]) {
            return Some((None, ep));
        }
    }

    static RE_HASH_FRAC: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = RE_HASH_FRAC
        .get_or_init(|| {
            Regex::new(r"(?i)#\s*0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])").unwrap()
        })
        .captures(stem)
    {
        if let Some(ep) = parse_fractional_value(&c[1]) {
            return Some((None, ep));
        }
    }

    static RE_KANJI_FRAC: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = RE_KANJI_FRAC
        .get_or_init(|| {
            Regex::new(r"(?i)(?:第\s*|(?:^|[^\d]))0*(\d{1,4}\.\d{1,2})(?:v\d+)?\s*[話话集화]")
                .unwrap()
        })
        .captures(stem)
    {
        if let Some(ep) = parse_fractional_value(&c[1]) {
            return Some((None, ep));
        }
    }

    None
}

fn extract_bare_fractional(stem: &str) -> Option<String> {
    static RECAP: OnceLock<Regex> = OnceLock::new();
    let re = RECAP.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[\s._\-\[(])0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])")
            .unwrap()
    });
    for c in re.captures_iter(stem) {
        let raw = &c[1];
        let int_part = raw.split('.').next().and_then(|s| s.parse::<i64>().ok());
        if let Some(n) = int_part {
            if matches!(
                n,
                264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160 | 1970..=2099
            ) {
                continue;
            }
        }
        if let Some(ep) = parse_fractional_value(raw) {
            return Some(ep);
        }
    }
    None
}

fn is_decimal_dot(stem: &str, dot_pos: usize) -> bool {
    let prefix = &stem[..dot_pos];
    let digit_start = prefix
        .bytes()
        .rposition(|b| !b.is_ascii_digit())
        .map_or(0, |idx| idx + 1);
    if digit_start == dot_pos {
        return false;
    }
    match prefix[digit_start..].parse::<i64>() {
        Ok(n) => !matches!(
            n,
            264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160 | 1970..=2099
        ),
        Err(_) => true,
    }
}

fn has_decimal_tail(after: &str) -> bool {
    let Some(rest) = after.strip_prefix('.') else {
        return false;
    };
    let digit_end = rest
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(rest.len());
    if digit_end == 0 {
        return false;
    }
    let digits = &rest[..digit_end];
    let tail = &rest[digit_end..];
    if tail.starts_with("bit")
        || tail.starts_with('p')
        || tail.starts_with('i')
        || tail.starts_with('k')
    {
        return false;
    }
    if let Ok(n) = digits.parse::<i64>() {
        if matches!(
            n,
            264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160 | 1970..=2099
        ) {
            return false;
        }
        if tail.starts_with("fps") && matches!(n, 24 | 25 | 30 | 50 | 60 | 120) {
            return false;
        }
    }
    true
}

fn strip_tag(stem: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    TAG.get_or_init(|| Regex::new(r"(?i)[\[(](?:ova|oad|sp|special)[\])]").unwrap())
        .replace_all(stem, " ")
        .into_owned()
}

#[test]
fn shared_episode_identities() {
    let cases: Vec<(String, String, Option<f64>)> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/episode_identity.json"
    ))
    .unwrap();
    for (stem, format, expected) in cases {
        let identity = SeriesIdentity::for_test(&[], None, format != "TV");
        let key = identity.key(&stem);
        assert_eq!(key.and_then(|s| s.parse::<f64>().ok()), expected, "{stem}");
    }
    for n in 1..=30 {
        for fraction in ["", ".5", ".25"] {
            for tag in ["24fps", "60fps", "10bit", "2024", "1080p", "x265"] {
                let file = format!("Show.S01E{n}{fraction}.{tag}");
                assert_eq!(
                    SeriesIdentity::default().key(&file),
                    Some(format!("{n}{fraction}")),
                    "{file}"
                );
            }
        }
    }
}

#[test]
fn fractional_identity_forms_and_season_guards() {
    let s1 = SeriesIdentity::for_test(&["Show".into()], Some(1), false);
    assert_eq!(s1.key("Show EP12.5").as_deref(), Some("12.5"));
    assert_eq!(s1.key("Show 1x13.5").as_deref(), Some("13.5"));
    assert_eq!(s1.key("Show #12.5").as_deref(), Some("12.5"));
    assert_eq!(s1.key("Show EP12.25").as_deref(), Some("12.25"));
    assert_eq!(s1.key("Show 第12.5話").as_deref(), Some("12.5"));
    assert_eq!(s1.key("Show S01E12.5").as_deref(), Some("12.5"));
    assert_eq!(s1.key("Show S01 E12.5").as_deref(), Some("12.5"));
    assert_eq!(s1.key("Show S02E12.5").as_deref(), Some("S02E12.5"));
    assert_eq!(s1.key("Show 2x13.5").as_deref(), Some("S02E13.5"));
    assert_eq!(s1.key("Show S00E12.5").as_deref(), Some("S12.5"));
    assert!(!s1.accepts("Show S02E12.5", "12.5"));
    assert!(!s1.accepts("Show S02E12.5", "5"));
    assert!(!s1.accepts("Show EP12.5", "5"));
    assert!(!s1.accepts("Show EP12.25", "25"));
    // Dotted episode still works after release year/tags, while decimal fragments never become integers.
    assert_eq!(s1.key("Show.2024.05.ja").as_deref(), Some("5"));
    assert_eq!(s1.key("Show.05.24fps.ja").as_deref(), Some("5"));
    assert_eq!(s1.key("Show.05.1080p.ja").as_deref(), Some("5"));
    assert_eq!(s1.key("Show.05.2024.ja").as_deref(), Some("5"));
    assert_eq!(s1.key("Show.23.976.ja"), None);
    assert_eq!(s1.key("Show.23.976fps.ja"), None);
    assert_eq!(s1.key("Show.29.97fps.ja"), None);
    assert_eq!(s1.key("Show.v1.5.ja"), None);
}

#[test]
fn rejected_season_does_not_fall_back_through_offset_or_multi_season_targets() {
    let s2_only_ep1 = SeriesIdentity {
        titles: vec!["Show".into()],
        standalone: false,
        targets: vec![KnownEpisodeTarget {
            ep_key: "1".into(),
            number: 1,
            tvdb_season: Some(2),
            tvdb_episode: Some(1),
            absolute_number: Some(13),
            video_path: String::new(),
        }],
        offset: 12,
    };
    assert_eq!(s2_only_ep1.key("Show.S01E13").as_deref(), Some("S01E13"));
    assert_eq!(s2_only_ep1.key("Show.S03E13").as_deref(), Some("S03E13"));
    assert_eq!(s2_only_ep1.key("Show.S01E02").as_deref(), Some("S01E02"));
    assert_eq!(s2_only_ep1.key("Show.S00E01").as_deref(), Some("S1"));
    assert_eq!(s2_only_ep1.key("Show - 13").as_deref(), Some("1"));
    assert_eq!(s2_only_ep1.key("Show.S02E01").as_deref(), Some("1"));
    assert_eq!(s2_only_ep1.key("Show.S02E13").as_deref(), Some("1"));
    assert_eq!(s2_only_ep1.key("Show.S02E02").as_deref(), Some("2"));

    // Multi-season AniList entry (cour 1 = TVDB S1, cour 2 = TVDB S2): S01E13 must not target ep 13.
    let multi_cour = SeriesIdentity {
        titles: vec!["Show".into()],
        standalone: false,
        targets: vec![
            KnownEpisodeTarget {
                ep_key: "1".into(),
                number: 1,
                tvdb_season: Some(1),
                tvdb_episode: Some(1),
                absolute_number: Some(1),
                video_path: String::new(),
            },
            KnownEpisodeTarget {
                ep_key: "13".into(),
                number: 13,
                tvdb_season: Some(2),
                tvdb_episode: Some(1),
                absolute_number: Some(13),
                video_path: String::new(),
            },
        ],
        offset: 0,
    };
    assert_eq!(multi_cour.key("Show.S01E13").as_deref(), Some("S01E13"));
    assert_eq!(multi_cour.key("Show.S02E01").as_deref(), Some("13"));

    // Ambiguous duplicate TVDB season-zero mapping must reject both regular targets.
    let dup_s0 = SeriesIdentity {
        titles: vec!["Show".into()],
        standalone: false,
        targets: vec![
            KnownEpisodeTarget {
                ep_key: "1".into(),
                number: 1,
                tvdb_season: Some(0),
                tvdb_episode: Some(1),
                absolute_number: None,
                video_path: String::new(),
            },
            KnownEpisodeTarget {
                ep_key: "2".into(),
                number: 2,
                tvdb_season: Some(0),
                tvdb_episode: Some(1),
                absolute_number: None,
                video_path: String::new(),
            },
        ],
        offset: 0,
    };
    assert!(!dup_s0.accepts("Show.S00E01", "1"));
    assert!(!dup_s0.accepts("Show.S00E01", "2"));
}
