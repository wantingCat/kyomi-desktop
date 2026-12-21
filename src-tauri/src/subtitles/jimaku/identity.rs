use super::*;

// Search, direct downloads and one-file archives must all agree about the
// target. A genuinely unnumbered file can still be selected manually.
#[derive(Default)]
pub(super) struct SeriesIdentity {
    titles: Vec<String>,
    standalone: bool,
    targets: Vec<KnownEpisodeTarget>,
    offset: i64,
}

impl SeriesIdentity {
    pub(super) fn load(conn: &Connection, id: i64) -> Result<Self> {
        let (titles, standalone) = conn.query_row(
            "SELECT title_romaji, title_english, title_native, format FROM media WHERE anilist_id = ?1",
            [id], |r| {
                let names = [r.get::<_,Option<String>>(0)?,r.get(1)?,r.get(2)?];
                let format = r.get::<_,Option<String>>(3)?;
                Ok((names.into_iter().flatten().collect(),matches!(format.as_deref(),Some("OVA"|"SPECIAL"))))
            }).optional()?.unwrap_or_default();
        let (mut targets, offset, _) = load_series_targets(conn, id)?;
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

    pub(super) fn accepts(&self, stem: &str, requested: &str) -> bool {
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
                        || t.number == n && t.tvdb_season.is_some_and(|s| s != season)
                }) {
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
        static RECAP: OnceLock<Regex> = OnceLock::new();
        if let Some(c) = RECAP
            .get_or_init(|| {
                Regex::new(
                    r"(?i)(?:^|[\s._\-\[(]|e)0*(\d{1,4}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])",
                )
                .unwrap()
            })
            .captures(stem)
        {
            return c[1].parse::<f64>().ok().map(|n| n.to_string());
        }
        static DOTTED: OnceLock<Regex> = OnceLock::new();
        let dotted = DOTTED
            .get_or_init(|| Regex::new(r"(?i)^[._](\d{1,4})(?:v\d+)?(?:[._\s\[(]|$)").unwrap());
        for (start, _) in stem.match_indices(['.', '_']) {
            if let Some(c) = dotted.captures(&stem[start..]) {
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
