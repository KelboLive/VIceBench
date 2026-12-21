//! Background freshness checks across every registered layer.
//!
//! The runtime-registry card's "Check for updates" is the manual, per-runner
//! flow (see [`crate::registry_update`]). This module is the automatic half:
//! a background thread re-checks every registered layer's upstream registry
//! on an interval and stores what it finds — it never writes anything. The
//! review-then-apply flow stays the only path that changes what the app
//! writes, so a user who never clicks anything keeps the shipped (vendored)
//! registries exactly as before.
//!
//! The frontend reads the stored results through the `layer_freshness`
//! command (local-only, safe on every tab mount) and surfaces them as a badge
//! on the runtime-registry card. When the active runner's freshness newly
//! reports an update, the thread notifies through the App's message slot so
//! the frontend toasts it (the telemetry stream carries it, same as every
//! other `App::notify` message).
//!
//! The per-layer check reuses [`crate::registry_update`]'s fetch + strict
//! parser + diff verbatim, so a background pass and a manual check can never
//! disagree about what upstream is.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use crate::{
    app::{App, MessageKind},
    registry_update,
    runner::LayerId,
};

/// How often the background pass re-checks every layer. Upstream registries
/// change a couple of times a day, so 30 minutes keeps every user current
/// without hammering the upstream hosts (one small raw-file fetch per layer).
pub const CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

// ── Status tokens ─────────────────────────────────────────────────────────

// `'static` tokens, not an enum: the wire generator only lowercases enum
// variants, so these cross the boundary verbatim — the same shape `page` and
// `when.kind` already use.
/// No background pass has covered this layer yet (the store is empty for it).
pub const STATUS_NEVER_CHECKED: &str = "never_checked";
/// The upstream registry matches the shipped baseline — nothing to review.
pub const STATUS_UP_TO_DATE: &str = "up_to_date";
/// The upstream registry has drifted — the review-then-apply flow has work.
pub const STATUS_UPDATE_AVAILABLE: &str = "update_available";
/// The layer has no upstream registry source (a runtime layer whose
/// `layers.json` entry names none) — there is nothing to check.
pub const STATUS_NO_REGISTRY: &str = "no_registry";
/// The fetch or parse failed — the vendored registry stays in effect.
pub const STATUS_ERROR: &str = "error";

/// What one background pass found for one layer.
#[derive(Clone, Debug)]
pub struct LayerFreshness {
    /// One of the [`STATUS_*`] tokens.
    pub status: &'static str,
    /// When the check ran, RFC3339 local time.
    pub checked_at: String,
    /// Where the upstream registry came from (None for no-registry/error).
    pub source_url: Option<String>,
    /// How many settings the upstream registry carries (None for
    /// no-registry/error).
    pub setting_count: Option<usize>,
    /// Total diff size (added + removed + changed + renamed pairs).
    pub change_count: usize,
    /// The failure reason when status is `error`.
    pub error: Option<String>,
}

// ── The per-layer check ───────────────────────────────────────────────────

/// Checks one layer's upstream registry: fetch + strict parse + diff against
/// the same baseline [`crate::commands::check_registry_update`] uses. Never
/// writes anything — the result is only stored for display; applying still
/// goes through the review-then-apply flow. Fetch/parse failures are recorded
/// as an `error` result rather than propagated: a background pass keeps going
/// for the other layers, and the badge reports the failure.
pub fn check_layer(runner: LayerId) -> LayerFreshness {
    let checked_at = chrono::Local::now().to_rfc3339();
    if runner.descriptor().registry_repo.is_empty() {
        return LayerFreshness {
            status: STATUS_NO_REGISTRY,
            checked_at,
            source_url: None,
            setting_count: None,
            change_count: 0,
            error: None,
        };
    }
    let outcome = registry_update::fetch_upstream(runner)
        .and_then(|(source_url, text)| {
            registry_update::parse_settings(&text).map(|upstream| (source_url, upstream))
        })
        .and_then(|(source_url, upstream)| {
            registry_update::baseline_registry(runner)
                .map(|baseline| (source_url, upstream, baseline))
        });
    match outcome {
        Ok((source_url, upstream, baseline)) => {
            let diff = registry_update::diff_registries(&baseline, &upstream);
            LayerFreshness {
                status: if diff.is_empty() {
                    STATUS_UP_TO_DATE
                } else {
                    STATUS_UPDATE_AVAILABLE
                },
                checked_at,
                source_url: Some(source_url),
                setting_count: Some(upstream.settings.len()),
                change_count: diff.added.len()
                    + diff.removed.len()
                    + diff.changed.len()
                    + diff.renamed_added.len()
                    + diff.renamed_removed.len(),
                error: None,
            }
        }
        Err(e) => LayerFreshness {
            status: STATUS_ERROR,
            checked_at,
            source_url: None,
            setting_count: None,
            change_count: 0,
            error: Some(format!("{e:#}")),
        },
    }
}

// ── Process-global store ─────────────────────────────────────────────────

/// The latest freshness result per layer serde id, written by the background
/// pass. Empty until the first pass completes; the `layer_freshness` command
/// reports `never_checked` for layers it doesn't contain yet.
static FRESHNESS: RwLock<BTreeMap<String, LayerFreshness>> = RwLock::new(BTreeMap::new());

fn lock_freshness() -> std::sync::RwLockWriteGuard<'static, BTreeMap<String, LayerFreshness>> {
    FRESHNESS.write().unwrap_or_else(|e| e.into_inner())
}

/// Serializes the store-touching tests: `FRESHNESS` is process-global and
/// `cargo test` runs tests in parallel, so two tests storing the same layer
/// would race. The command-level tests in `commands/tests.rs` take the same
/// lock.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Stores one layer's freshness result.
pub fn store(runner: LayerId, freshness: LayerFreshness) {
    lock_freshness().insert(runner.descriptor().id.to_string(), freshness);
}

/// The stored freshness result for one layer, if a pass has covered it.
pub fn get(runner: LayerId) -> Option<LayerFreshness> {
    FRESHNESS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(runner.descriptor().id)
        .cloned()
}

// ── Background pass ──────────────────────────────────────────────────────

/// One pass: check every registered layer and store the results, in
/// [`LayerId::all`] order. Returns them so the caller can inspect what the
/// pass found (the spawn loop toasts off the active runner's result).
pub fn check_all() -> Vec<(LayerId, LayerFreshness)> {
    LayerId::all()
        .into_iter()
        .map(|runner| {
            let freshness = check_layer(runner);
            store(runner, freshness.clone());
            (runner, freshness)
        })
        .collect()
}

/// Spawns the background freshness thread: the first pass runs right after
/// startup, then every [`CHECK_INTERVAL`]. When the active runner's status
/// transitions into `update_available` — including on the first pass, so a
/// fresh install hears about pending updates — the thread notifies through
/// the App's message slot; the telemetry stream carries it to the frontend as
/// a toast. A repeat of the same status stays silent, so the user isn't
/// nagged every interval about a diff they already see on the card, and
/// switching runners doesn't re-toast (the card's badge follows the new
/// runner). The thread never writes registries or config — it only reads
/// upstream and stores results.
pub fn spawn(app: Arc<Mutex<App>>) {
    // `Builder::spawn` (not `thread::spawn`) so a thread-creation failure
    // returns `Err` instead of panicking through Tauri's setup — same
    // discipline as `telemetry::spawn`. The freshness badge is absent without
    // it, so the failure is logged for the error export.
    if let Err(e) = std::thread::Builder::new()
        .name("layer-freshness".to_string())
        .spawn(move || {
            // (active runner's serde id, its last status) — the toast fires on
            // a transition INTO update_available for the same runner; `None`
            // (first pass) counts as "not update_available", so a pending
            // update toasts once.
            let mut last: Option<(String, &'static str)> = None;
            loop {
                let results = check_all();
                let active = {
                    let guard = app.lock().unwrap_or_else(|e| e.into_inner());
                    guard.config.active_runner()
                };
                if let Some(runner) = active
                    && let Some((_, freshness)) = results.iter().find(|(r, _)| *r == runner)
                {
                    let id = runner.descriptor().id;
                    let newly_available = freshness.status == STATUS_UPDATE_AVAILABLE
                        && last.as_ref().is_none_or(|(last_id, last_status)| {
                            last_id == id && *last_status != STATUS_UPDATE_AVAILABLE
                        });
                    if newly_available {
                        let mut guard = app.lock().unwrap_or_else(|e| e.into_inner());
                        guard.notify(
                            format!(
                                "{}'s upstream registry has updates — review them under Game settings → Advanced — runtime registry.",
                                runner.display_name()
                            ),
                            MessageKind::Info,
                        );
                    }
                    last = Some((id.to_string(), freshness.status));
                }
                std::thread::sleep(CHECK_INTERVAL);
            }
        })
    {
        eprintln!("layer-freshness: background thread failed to spawn: {e}");
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn sample(status: &'static str, change_count: usize) -> LayerFreshness {
        LayerFreshness {
            status,
            checked_at: "2026-12-21T12:00:00+00:00".to_string(),
            source_url: Some("https://example.invalid/settings.rs".to_string()),
            setting_count: Some(42),
            change_count,
            error: None,
        }
    }

    #[test]
    fn store_and_get_round_trip() {
        let _guard = test_lock();
        store(LayerId::VODKA, sample(STATUS_UPDATE_AVAILABLE, 3));
        let got = get(LayerId::VODKA).expect("just stored");
        assert_eq!(got.status, STATUS_UPDATE_AVAILABLE);
        assert_eq!(got.change_count, 3);
        assert_eq!(got.setting_count, Some(42));
        assert_eq!(
            got.source_url.as_deref(),
            Some("https://example.invalid/settings.rs")
        );
    }

    #[test]
    fn get_is_none_for_an_uncovered_layer() {
        let _guard = test_lock();
        // LARPCity is never stored here, and under the lock no other test
        // stores it either, so the read is deterministic.
        assert!(get(LayerId::LARP_CITY).is_none());
    }
}
