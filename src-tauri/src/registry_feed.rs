//! The settings-registry feed: the app's first-read source for each layer's
//! upstream registry.
//!
//! A scheduled CI job in ViceBench (`.github/workflows/publish-feed.yml`) runs
//! `src/bin/feed_publish.rs`, which fetches each built-in layer's upstream
//! `settings.rs` with the app's own strict fetch + parse path
//! ([`crate::registry_update`]) and publishes one normalized JSON per layer
//! plus an index to the public feed repo ([`FEED_REPO`]). This module is the
//! consuming half: [`fetch_layer`] reads the feed first, and the caller
//! ([`crate::layer_freshness`]) falls back to its own direct fetch whenever
//! the feed is missing, stale, off-shape, or points at a different source
//! than this build would fetch.
//!
//! One shape serves both sides by design: the publisher and the consumer share
//! these types, and the publisher reuses the app's parser, so a normalization
//! change can never drift from what the app would parse locally.
//!
//! The feed is a cache, not a source of truth: every miss — unpublished,
//! unreachable, stale, wrong version, wrong layer, different source — is an
//! error the caller answers with the authoritative direct fetch, so a broken
//! feed degrades to the pre-feed behavior instead of serving stale data.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::{registry_update, runner::LayerId};

// ── Feed constants ────────────────────────────────────────────────────────

/// The feed repo: public, published by the scheduled workflow.
pub const FEED_REPO: &str = "KelboLive/vicebench-feed";
/// The feed repo's branch the app reads.
pub const FEED_REF: &str = "main";
/// Feed schema version. Bump when the JSON shape changes incompatibly; a feed
/// file at any other version is rejected and the caller falls back.
pub const FEED_VERSION: u32 = 1;
/// How old a feed file may be before the app treats it as stale and falls
/// back to the direct fetch. The publisher runs every 6 hours (see
/// `.github/workflows/publish-feed.yml`), so 24 hours gives 4× headroom: a
/// healthy feed always reads as fresh, and a publisher that misses a few runs
/// degrades to today's behavior (direct fetch) rather than serving stale data.
pub const FEED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

// ── Feed shapes (shared with the publisher) ───────────────────────────────

/// The normalized shape of one layer's feed file. Field order is stable so
/// the feed repo's diffs read across runs.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LayerFeed {
    /// Feed schema version (see [`FEED_VERSION`]).
    pub version: u32,
    /// The layer id the app addresses this feed by ("vodka" etc.).
    pub layer: String,
    /// RFC 3339 timestamp of when this feed was generated (UTC).
    pub generated_at: String,
    /// Where the upstream registry lives, so the app can tell whether its
    /// fallback would hit the same source.
    pub source: SourceFeed,
    /// The parsed settings, in the app's normalized shape.
    pub settings: SettingsFeed,
}

/// Upstream provenance for one layer's registry.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourceFeed {
    pub repo: String,
    pub path: String,
    pub r#ref: String,
    /// Gitea/Forgejo host for non-GitHub repos; `None` = GitHub raw.
    pub host: Option<String>,
}

/// The normalized settings shape — the same [`ParsedRegistry`] the app parses
/// locally, serialized field-for-field.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SettingsFeed {
    pub settings: Vec<registry_update::SettingRecord>,
    pub renamed_keys: Vec<(String, String)>,
}

impl From<SettingsFeed> for registry_update::ParsedRegistry {
    fn from(feed: SettingsFeed) -> Self {
        Self {
            settings: feed.settings,
            renamed_keys: feed.renamed_keys,
        }
    }
}

impl From<&registry_update::ParsedRegistry> for SettingsFeed {
    fn from(parsed: &registry_update::ParsedRegistry) -> Self {
        Self {
            settings: parsed.settings.clone(),
            renamed_keys: parsed.renamed_keys.clone(),
        }
    }
}

/// The index file: one row per layer, so the app can discover feeds without
/// probing for each layer id.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IndexFeed {
    pub version: u32,
    pub generated_at: String,
    pub layers: Vec<IndexRow>,
}

/// One index row.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IndexRow {
    pub layer: String,
    pub file: String,
    pub repo: String,
    pub r#ref: String,
    pub setting_count: usize,
}

// ── Feed URLs ─────────────────────────────────────────────────────────────

/// The index document's raw URL.
pub fn index_url() -> String {
    format!("https://raw.githubusercontent.com/{FEED_REPO}/{FEED_REF}/index.json")
}

/// One layer's feed file's raw URL, from the index's file name.
pub fn layer_url(file: &str) -> String {
    format!("https://raw.githubusercontent.com/{FEED_REPO}/{FEED_REF}/{file}")
}

/// The layer's upstream source, spelled the same way the app's fallback fetch
/// would reach it. Shared with the publisher so both sides write/read the
/// same provenance.
pub fn layer_source(layer: LayerId) -> SourceFeed {
    let d = layer.descriptor();
    SourceFeed {
        repo: d.registry_repo.to_string(),
        path: registry_update::SETTINGS_PATH.to_string(),
        r#ref: d.registry_ref.to_string(),
        host: d.registry_host.map(str::to_string),
    }
}

// ── Validation (pure — no network) ────────────────────────────────────────

/// Validates one feed file against what this build expects, purely: version,
/// layer id, freshness, and source match. `now` is injected so the freshness
/// branch is testable without waiting. A future timestamp (clock skew) reads
/// as fresh — the age is negative, which is never over the max.
pub fn check_feed(
    feed: &LayerFeed,
    runner: LayerId,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let id = runner.descriptor().id;
    if feed.version != FEED_VERSION {
        bail!(
            "feed for {id} is version {} — this build reads version {FEED_VERSION}",
            feed.version
        );
    }
    if feed.layer != id {
        bail!("feed file for {id} carries layer \"{}\"", feed.layer);
    }
    let generated =
        chrono::DateTime::parse_from_rfc3339(&feed.generated_at).with_context(|| {
            format!(
                "feed for {id} has an unparseable generated_at \"{}\"",
                feed.generated_at
            )
        })?;
    let age_secs = now.timestamp() - generated.timestamp();
    if age_secs > FEED_MAX_AGE.as_secs() as i64 {
        bail!(
            "feed for {id} is {}h old (max {}h)",
            age_secs / 3600,
            FEED_MAX_AGE.as_secs() / 3600
        );
    }
    if !registry_update::source_matches(
        &feed.source.repo,
        &feed.source.path,
        &feed.source.r#ref,
        feed.source.host.as_deref(),
        runner,
    ) {
        bail!("feed for {id} points at a different source than this build fetches");
    }
    Ok(())
}

/// The index names each layer's file, and the app builds a fetch URL from the
/// name — so it must be a plain file name: no separators, no traversal.
fn valid_file_name(file: &str) -> bool {
    !file.is_empty()
        && file.ends_with(".json")
        && !file.contains('/')
        && !file.contains('\\')
        && !file.contains("..")
}

// ── Fetch ─────────────────────────────────────────────────────────────────

/// Fetch budget for the feed: shorter than the direct-fetch budget on purpose
/// — the feed is a cache, so an unreachable one fails fast and the caller
/// falls back to the authoritative direct fetch.
const FEED_TIMEOUT: Duration = Duration::from_secs(15);

/// One lazily-built, shared ureq agent: a fresh agent per fetch would rebuild
/// the TLS stack and connection pool every time (the feed read runs index +
/// layer file per check, and the freshness check can fire several times a
/// day). The agent is Send+Sync and immutable, so sharing it across threads
/// is safe; ureq's own docs recommend exactly this pattern.
fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(FEED_TIMEOUT))
            .build()
            .new_agent()
    })
}

/// Fetches and parses one feed JSON document.
fn fetch_json<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T> {
    let mut response = match agent()
        .get(url)
        .header("User-Agent", registry_update::USER_AGENT)
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => {
            bail!("feed fetch failed for {url}: HTTP 404 — the feed has not been published yet")
        }
        Err(other) => bail!("feed fetch failed for {url}: {other}"),
    };
    let text = response
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading the feed response from {url}"))?;
    serde_json::from_str(&text).with_context(|| format!("parsing the feed response from {url}"))
}

/// Fetches one built-in layer's registry from the feed: index → row → layer
/// file → validate. `Ok` carries the upstream source URL (reconstructed from
/// the feed's provenance, so the badge shows where the registry really comes
/// from) and the parsed registry. Any miss — feed not published, unreachable,
/// stale, off-shape, wrong version, different source — is an `Err`, and the
/// caller falls back to its own direct fetch. Runtime-registered layers are
/// never in the feed (the publisher only covers the built-ins), so they fail
/// here without a network round-trip.
pub fn fetch_layer(runner: LayerId) -> Result<(String, registry_update::ParsedRegistry)> {
    if !LayerId::ALL.contains(&runner) {
        bail!(
            "{} is not in the feed (built-ins only)",
            runner.descriptor().id
        );
    }
    let index = fetch_json::<IndexFeed>(&index_url())?;
    if index.version != FEED_VERSION {
        bail!(
            "feed index is version {} — this build reads version {FEED_VERSION}",
            index.version
        );
    }
    let row = index
        .layers
        .iter()
        .find(|row| row.layer == runner.descriptor().id)
        .with_context(|| format!("feed index has no row for {}", runner.descriptor().id))?;
    if !valid_file_name(&row.file) {
        bail!(
            "feed index names an invalid file for {}: \"{}\"",
            runner.descriptor().id,
            row.file
        );
    }
    let feed = fetch_json::<LayerFeed>(&layer_url(&row.file))?;
    check_feed(&feed, runner, chrono::Utc::now())?;
    let source_url = registry_update::upstream_url(
        &feed.source.repo,
        &feed.source.path,
        &feed.source.r#ref,
        feed.source.host.as_deref(),
    );
    Ok((source_url, feed.settings.into()))
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use chrono::TimeZone;

    /// A fixed "now" so the freshness branch is deterministic.
    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .unwrap()
    }

    fn record(key: &str) -> registry_update::SettingRecord {
        registry_update::SettingRecord {
            key: key.to_string(),
            label: key.to_string(),
            about: "a".to_string(),
            page: "picture".to_string(),
            target: "Field".to_string(),
            at_launch: false,
            upscaler_scale: false,
            choices: vec![registry_update::ChoiceRecord {
                text: "off".to_string(),
                value: 0.0,
            }],
            when: registry_update::WhenRecord::Now,
            env: None,
        }
    }

    fn parsed() -> registry_update::ParsedRegistry {
        registry_update::ParsedRegistry {
            settings: vec![record("first_person_fov"), record("vsync")],
            renamed_keys: vec![("old_key".to_string(), "new_key".to_string())],
        }
    }

    /// A valid VODKA feed file, freshly generated.
    fn feed(generated_at: &str) -> LayerFeed {
        LayerFeed {
            version: FEED_VERSION,
            layer: "vodka".to_string(),
            generated_at: generated_at.to_string(),
            source: layer_source(LayerId::VODKA),
            settings: SettingsFeed::from(&parsed()),
        }
    }

    #[test]
    fn a_fresh_matching_feed_passes() {
        let f = feed("2026-12-21T06:00:00Z");
        check_feed(&f, LayerId::VODKA, now()).expect("fresh, matching feed must pass");
    }

    #[test]
    fn a_stale_feed_is_rejected() {
        // 25h old — over the 24h max, so the caller falls back.
        let f = feed("2026-12-20T11:00:00Z");
        assert!(check_feed(&f, LayerId::VODKA, now()).is_err());
    }

    #[test]
    fn a_feed_at_exactly_the_max_age_is_fresh() {
        let f = feed("2026-12-20T12:00:00Z");
        check_feed(&f, LayerId::VODKA, now()).expect("exactly the max age is still fresh");
    }

    #[test]
    fn an_unparseable_generated_at_is_rejected() {
        let f = feed("not-a-date");
        assert!(check_feed(&f, LayerId::VODKA, now()).is_err());
    }

    #[test]
    fn a_future_timestamp_reads_as_fresh() {
        // Clock skew on the publisher: a future timestamp is never "over the
        // max", so it reads as fresh rather than rejecting the whole feed.
        let f = feed("2026-12-21T18:00:00Z");
        check_feed(&f, LayerId::VODKA, now()).expect("a future timestamp reads as fresh");
    }

    #[test]
    fn a_wrong_version_is_rejected() {
        let mut f = feed("2026-12-21T06:00:00Z");
        f.version = FEED_VERSION + 1;
        assert!(check_feed(&f, LayerId::VODKA, now()).is_err());
    }

    #[test]
    fn a_wrong_layer_is_rejected() {
        // A file addressed to VODKA that carries another layer's data.
        let mut f = feed("2026-12-21T06:00:00Z");
        f.layer = "larpcity".to_string();
        assert!(check_feed(&f, LayerId::VODKA, now()).is_err());
    }

    #[test]
    fn a_different_source_is_rejected() {
        // The layer's source map moved since the feed was published: the feed
        // is from a different source than this build's fallback reaches.
        let mut f = feed("2026-12-21T06:00:00Z");
        f.source.repo = "someone-else/vodka".to_string();
        assert!(check_feed(&f, LayerId::VODKA, now()).is_err());
    }

    #[test]
    fn the_feed_shape_round_trips_through_json() {
        // The publisher and the consumer share these types: serialize what the
        // publisher writes, deserialize what the consumer reads, and the
        // settings must come back identical.
        let f = feed("2026-12-21T06:00:00Z");
        let text = serde_json::to_string(&f).unwrap();
        let back: LayerFeed = serde_json::from_str(&text).unwrap();
        check_feed(&back, LayerId::VODKA, now()).expect("round-tripped feed must pass");
        let registry: registry_update::ParsedRegistry = back.settings.into();
        assert_eq!(registry, parsed());
    }

    #[test]
    fn file_names_must_be_plain_json_names() {
        assert!(valid_file_name("vodka.json"));
        assert!(valid_file_name("larpmorebetter.json"));
        assert!(!valid_file_name(""));
        assert!(!valid_file_name("vodka.txt"));
        assert!(!valid_file_name("../evil.json"));
        assert!(!valid_file_name("a/b.json"));
        assert!(!valid_file_name("a\\b.json"));
    }

    #[test]
    fn the_feed_urls_are_the_feed_repo_raw_urls() {
        assert_eq!(
            index_url(),
            "https://raw.githubusercontent.com/KelboLive/vicebench-feed/main/index.json"
        );
        assert_eq!(
            layer_url("vodka.json"),
            "https://raw.githubusercontent.com/KelboLive/vicebench-feed/main/vodka.json"
        );
    }

    #[test]
    fn runtime_layers_are_not_in_the_feed_without_a_request() {
        // The publisher only covers the built-ins, so a runtime layer fails
        // before any network round-trip.
        crate::runtime_registry::inject_standard_test_layers();
        let runtime: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        assert!(fetch_layer(runtime).is_err());
    }
}
