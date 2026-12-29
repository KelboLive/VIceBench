//! feed_publish — the CI publisher for the ViceBench settings-registry feed.
//!
//! Fetches each layer's upstream `settings.rs` with the app's own strict
//! fetch + parse path ([`vicebench::registry_update`]), normalizes the parsed
//! registry into a stable JSON shape, and writes one file per layer plus an
//! index into an output directory. The feed repo's scheduled workflow runs
//! this and pushes the result; the app reads the JSON first and falls back to
//! its own direct fetch when the feed is missing or stale.
//!
//! One parser serves both sides by design: this binary calls the exact
//! `fetch_upstream`/`parse_settings` the app uses, and writes the exact
//! [`vicebench::registry_feed`] shapes the app reads — so a normalization
//! change here can never drift from what the app would parse locally.
//!
//! Usage:
//!   feed_publish <output-dir>
//!
//! Writes `<output-dir>/index.json` and `<output-dir>/<layer-id>.json` per
//! registered layer. A layer that can't be fetched or read is left out of the
//! index, with a warning on the run, and the app asks that layer's own source
//! instead. One project moving its code used to stop the feed for all of them.
//!
//! Exit codes: 0 when every layer published, 2 when one or more were left out
//! (the partial feed is still written — the workflow pushes it, then fails the
//! run so a silent drop can't pass as green), and 1 when none could be read.

use std::path::Path;

use vicebench::{registry_feed, registry_update, runner::LayerId};

fn main() {
    match run() {
        Ok(dropped) => {
            if dropped > 0 {
                eprintln!(
                    "feed_publish: {dropped} layer(s) left out of the feed — partial publish"
                );
                std::process::exit(2);
            }
        }
        Err(e) => {
            eprintln!("feed_publish failed: {e:#}");
            std::process::exit(1);
        }
    }
}

/// Fetches and publishes every layer that has a registry. Returns the number of
/// layers left out (fetch or parse failed) — the caller turns that into the
/// exit code. Errors only when *no* layer could be read.
fn run() -> anyhow::Result<usize> {
    let out_dir = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("usage: feed_publish <output-dir>"))?;
    let out_dir = Path::new(&out_dir);
    std::fs::create_dir_all(out_dir)?;

    let generated_at = utc_now();
    let mut rows = Vec::new();
    let mut dropped = 0usize;

    for layer in LayerId::ALL {
        // Darner has no list of settings to publish.
        if layer.descriptor().registry_repo.is_empty() {
            continue;
        }
        let read = registry_update::fetch_upstream(layer)
            .and_then(|(url, text)| Ok((url, registry_update::parse_settings(&text)?)));
        let (url, parsed) = match read {
            Ok(read) => read,
            Err(e) => {
                println!("::warning::{} left out: {e:#}", layer.display_name());
                dropped += 1;
                continue;
            }
        };
        let source = registry_feed::layer_source(layer);
        let count = parsed.settings.len();
        let file = format!("{}.json", layer.descriptor().id);

        rows.push(registry_feed::IndexRow {
            layer: layer.descriptor().id.to_string(),
            file: file.clone(),
            repo: source.repo.clone(),
            r#ref: source.r#ref.clone(),
            setting_count: count,
        });

        let feed = registry_feed::LayerFeed {
            version: registry_feed::FEED_VERSION,
            layer: layer.descriptor().id.to_string(),
            generated_at: generated_at.clone(),
            source,
            settings: registry_feed::SettingsFeed {
                settings: parsed.settings,
                renamed_keys: parsed.renamed_keys,
            },
        };

        write_json(&out_dir.join(&file), &feed)?;
        println!("published {file} ({count} settings) from {url}");
    }

    if rows.is_empty() {
        anyhow::bail!("no layer's settings could be read");
    }
    let index = registry_feed::IndexFeed {
        version: registry_feed::FEED_VERSION,
        generated_at,
        layers: rows,
    };
    write_json(&out_dir.join("index.json"), &index)?;
    println!("wrote index.json with {} layers", index.layers.len());
    Ok(dropped)
}

/// Writes `value` as pretty-printed JSON with a trailing newline, so the
/// feed repo's diffs stay readable across runs.
fn write_json(path: &Path, value: &impl serde::Serialize) -> anyhow::Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text)?;
    Ok(())
}

/// Current UTC time as an RFC 3339 string (second precision — the feed's
/// freshness granularity is a run, not a millisecond).
fn utc_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Days-since-epoch to Y/M/D (Howard Hinnant's algorithm), no chrono dep.
    let days = secs / 86_400;
    let time = secs % 86_400;
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

/// Days since 1970-01-01 to a (year, month, day) tuple.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_552), (2023, 7, 14));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn utc_now_is_rfc3339_shape() {
        let now = utc_now();
        assert_eq!(now.len(), 20, "expected YYYY-MM-DDTHH:MM:SSZ, got {now}");
        assert!(now.ends_with('Z'));
        assert_eq!(now.as_bytes()[4], b'-');
        assert_eq!(now.as_bytes()[7], b'-');
        assert_eq!(now.as_bytes()[10], b'T');
    }
}
