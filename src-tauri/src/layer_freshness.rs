//! Background freshness checks across every registered layer.
//!
//! The runtime-registry card's "Check for updates" is the manual, per-runner
//! flow (see [`crate::registry_update`]). This module is the automatic half:
//! a background thread re-checks every registered layer's upstream registry
//! on an interval and stores what it finds. By default it never writes
//! anything — the review-then-apply flow stays the only path that changes what
//! the app writes, so a user who never clicks anything keeps the shipped
//! (vendored) registries exactly as before.
//!
//! The one exception is the opt-in auto-apply (App Settings → Run defaults,
//! `auto_apply_additive`): when it's on, a pass applies a built-in layer's
//! upstream registry WITHOUT review when the diff is purely additive — only
//! brand-new settings, zero removals, zero changed values, zero renames. Any
//! other drift (a removal, a changed value, a rename) stays a manual
//! review-then-apply, runtime-registered layers are never auto-applied, and
//! nothing is written while the toggle is off or a run is in flight.
//!
//! The frontend reads the stored results through the `layer_freshness`
//! command (local-only, safe on every tab mount) and surfaces them as a badge
//! on the runtime-registry card. When the active runner's freshness newly
//! reports an update — or an auto-apply lands for it — the thread notifies
//! through the App's message slot so the frontend toasts it (the telemetry
//! stream carries it, same as every other `App::notify` message).
//!
//! The per-layer check reads the normalized feed first (see
//! [`crate::registry_feed`]) — one small JSON fetch per layer instead of a
//! full upstream fetch — and falls back to [`crate::registry_update`]'s direct
//! fetch + strict parse whenever the feed is missing, stale, off-shape, or
//! points at a different source. The diff engine is shared verbatim, so a
//! background pass and a manual check judge drift the same way; the feed's
//! only cost is that it can lag upstream by up to the publish cadence.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use crate::{
    app::{App, MessageKind},
    registry_feed, registry_update,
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

/// What one background pass found for one layer, plus the raw pieces the
/// auto-apply path needs: the parsed upstream registry and the diff against
/// the active baseline. [`check_all`] stores only [`LayerCheck::freshness`]
/// (the display shape the `layer_freshness` command reports); the spawn loop
/// reads the other two to auto-apply purely-additive diffs for built-ins.
pub struct LayerCheck {
    /// The display result stored for the badge and the toast.
    pub freshness: LayerFreshness,
    /// The parsed upstream registry, when the fetch + parse succeeded.
    pub upstream: Option<registry_update::ParsedRegistry>,
    /// The diff against the active baseline (override-aware), when the fetch +
    /// parse + baseline all succeeded.
    pub diff: Option<registry_update::RegistryDiff>,
}

// ── The per-layer check ───────────────────────────────────────────────────

/// Checks one layer's upstream registry: feed first, direct fetch as the
/// fallback (see [`fetch_registry`]), then the same baseline
/// [`crate::commands::check_registry_update`] uses (which is override-aware —
/// see [`crate::registry_update::baseline_registry`]). This function never
/// writes anything — it returns the display result plus the raw upstream/diff
/// pieces; whether those get applied is the spawn loop's opt-in auto-apply
/// decision, and manual applying still goes through the review-then-apply
/// flow. Fetch/parse failures are recorded as an `error` result rather than
/// propagated: a background pass keeps going for the other layers, and the
/// badge reports the failure.
pub fn check_layer(runner: LayerId) -> LayerCheck {
    let checked_at = chrono::Local::now().to_rfc3339();
    if runner.descriptor().registry_repo.is_empty() {
        return LayerCheck {
            freshness: LayerFreshness {
                status: STATUS_NO_REGISTRY,
                checked_at,
                source_url: None,
                setting_count: None,
                change_count: 0,
                error: None,
            },
            upstream: None,
            diff: None,
        };
    }
    let outcome = fetch_registry(runner).and_then(|(source_url, upstream)| {
        registry_update::baseline_registry(runner).map(|baseline| (source_url, upstream, baseline))
    });
    match outcome {
        Ok((source_url, upstream, baseline)) => {
            let diff = registry_update::diff_registries(&baseline, &upstream);
            LayerCheck {
                freshness: LayerFreshness {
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
                },
                upstream: Some(upstream),
                diff: Some(diff),
            }
        }
        Err(e) => LayerCheck {
            freshness: LayerFreshness {
                status: STATUS_ERROR,
                checked_at,
                source_url: None,
                setting_count: None,
                change_count: 0,
                error: Some(format!("{e:#}")),
            },
            upstream: None,
            diff: None,
        },
    }
}

/// Fetches one layer's upstream registry: the normalized feed first (see
/// [`crate::registry_feed`]), falling back to the direct fetch + strict parse
/// when the feed misses — unpublished, unreachable, stale, off-shape, or
/// pointing at a different source. When the direct fetch fails too, the error
/// carries the feed's failure as well, so a both-sides-down result says what
/// was tried. The feed path returns the upstream source URL reconstructed from
/// the feed's provenance, so the badge shows where the registry really comes
/// from, not the feed's own URL.
fn fetch_registry(runner: LayerId) -> anyhow::Result<(String, registry_update::ParsedRegistry)> {
    match registry_feed::fetch_layer(runner) {
        Ok(hit) => Ok(hit),
        Err(feed_err) => registry_update::fetch_upstream(runner)
            .and_then(|(url, text)| {
                registry_update::parse_settings(&text).map(|upstream| (url, upstream))
            })
            .map_err(|direct_err| {
                anyhow::anyhow!("{feed_err:#}; direct fetch also failed: {direct_err:#}")
            }),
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

/// Empties the store. Test-only: the store is process-global and `cargo test`
/// runs tests in parallel, so a test that asserts "nothing stored yet" must
/// start from a guaranteed-empty store — another test may have stored a layer
/// earlier in the run.
#[cfg(test)]
pub(crate) fn clear() {
    lock_freshness().clear();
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

/// One pass: check every registered layer and store the display results, in
/// [`LayerId::all`] order. Returns the full [`LayerCheck`]s (freshness plus the
/// raw upstream/diff) so the caller can inspect what the pass found — the spawn
/// loop toasts off the active runner's result and auto-applies purely-additive
/// diffs for built-ins.
pub fn check_all() -> Vec<(LayerId, LayerCheck)> {
    LayerId::all()
        .into_iter()
        .map(|runner| {
            let check = check_layer(runner);
            store(runner, check.freshness.clone());
            (runner, check)
        })
        .collect()
}

// ── Auto-apply (opt-in, additive-only, built-ins only) ────────────────────

/// Whether a diff is purely additive: only brand-new settings, no removals, no
/// changed values, no renamed pairs. This is the ONLY shape auto-apply touches
/// — anything else (a removal, a changed value, a rename) stays a manual
/// review-then-apply, because those can change what an existing setting means.
fn is_purely_additive(diff: &registry_update::RegistryDiff) -> bool {
    !diff.added.is_empty()
        && diff.removed.is_empty()
        && diff.changed.is_empty()
        && diff.renamed_added.is_empty()
        && diff.renamed_removed.is_empty()
}

/// Whether a layer is one of the three built-ins — auto-apply's scope. A
/// runtime-registered layer is never auto-applied; it stays manual.
fn is_builtin(runner: LayerId) -> bool {
    LayerId::ALL.contains(&runner)
}

/// Applies one built-in layer's upstream registry without review (the opt-in
/// auto-apply path): builds the same [`registry_update::PendingCheck`] the
/// manual apply consumes and persists it next to the exe, returning the new
/// override store for the caller to swap in. The disk write is real I/O, so the
/// caller runs this off any lock; a failure is logged, not propagated.
fn auto_apply(
    runner: LayerId,
    upstream: registry_update::ParsedRegistry,
    source_url: String,
) -> anyhow::Result<registry_update::OverrideStore> {
    let check = registry_update::PendingCheck {
        source_url,
        fetched_at: chrono::Local::now().to_rfc3339(),
        registry: upstream,
    };
    registry_update::persist_override(runner, check)
}

/// Spawns the background freshness thread: the first pass runs right after
/// startup, then every [`CHECK_INTERVAL`]. Two things the thread tells the user
/// about, both through the App's message slot (the telemetry stream carries
/// them to the frontend as a toast):
///
/// - A transition INTO `update_available` for the active runner — including on
///   the first pass, so a fresh install hears about pending updates — points at
///   the review-then-apply flow.
/// - An auto-apply that landed for the active runner (opt-in, additive-only,
///   built-ins only) reports what was applied without review.
///
/// A repeat of the same status stays silent, so the user isn't nagged every
/// interval about a diff they already see on the card, and switching runners
/// doesn't re-toast (the card's badge follows the new runner). Auto-apply only
/// writes when the toggle is on, the layer is a built-in, the diff is purely
/// additive, and no run is in flight; every other pass only reads upstream and
/// stores results.
pub fn spawn(app: Arc<Mutex<App>>) {
    // `Builder::spawn` (not `thread::spawn`) so a thread-creation failure
    // returns `Err` instead of panicking through Tauri's setup — same
    // discipline as `telemetry::spawn`. The freshness badge is absent without
    // it, so the failure is logged for the error export.
    if let Err(e) = std::thread::Builder::new()
        .name("layer-freshness".to_string())
        .spawn(move || {
            // (active runner's serde id, its last effective status) — the toast
            // fires on a transition INTO update_available for the same runner;
            // `None` (first pass) counts as "not update_available", so a pending
            // update toasts once. An auto-apply records up_to_date as the
            // effective status, so it doesn't re-toast as "pending".
            let mut last: Option<(String, &'static str)> = None;
            loop {
                let results = check_all();
                // Snapshot what the pass needs under one lock: the active runner
                // (for the toast), the busy gate (auto-apply never writes
                // mid-run), and the opt-in flag.
                let (active, busy, auto_apply_on) = {
                    let guard = app.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        guard.config.active_runner(),
                        guard.is_busy(),
                        guard.config.auto_apply_additive,
                    )
                };
                // Auto-apply purely-additive diffs for built-in layers, when
                // opted in and not mid-run. Off the app lock (the disk write
                // shouldn't hold it). Each applied layer's stored freshness is
                // refreshed to up-to-date — the override now matches upstream —
                // so the badge goes quiet and doesn't re-toast.
                let mut auto_applied: Vec<LayerId> = Vec::new();
                if auto_apply_on && !busy {
                    for (runner, check) in &results {
                        if !is_builtin(*runner) {
                            continue;
                        }
                        let (Some(upstream), Some(diff)) = (&check.upstream, &check.diff) else {
                            continue;
                        };
                        if !is_purely_additive(diff) {
                            continue;
                        }
                        // Re-check busy under the lock immediately before each
                        // write: the snapshot above predates the (slow) upstream
                        // checks, and a run/suite can start in between. Narrowing
                        // the window to just before the write keeps a registry
                        // swap from landing mid-suite. The residual TOCTOU (a run
                        // starting between this check and the disk write) is the
                        // accepted low-probability remainder — the write itself
                        // runs off the App lock (disk-I/O discipline).
                        let busy_now = {
                            let guard = app.lock().unwrap_or_else(|e| e.into_inner());
                            guard.is_busy()
                        };
                        if busy_now {
                            break;
                        }
                        let source_url = check.freshness.source_url.clone().unwrap_or_default();
                        match auto_apply(*runner, upstream.clone(), source_url) {
                            // `persist_override` (inside `auto_apply`) already
                            // swapped the in-memory store and dropped the ini
                            // cache under one lock (the lost-update fix), so
                            // there is no separate `set_overrides` here.
                            Ok(_) => {
                                let mut freshness = check.freshness.clone();
                                freshness.status = STATUS_UP_TO_DATE;
                                freshness.change_count = 0;
                                store(*runner, freshness);
                                auto_applied.push(*runner);
                            }
                            Err(e) => eprintln!(
                                "layer-freshness: auto-apply for {} failed: {e:#}",
                                runner.display_name()
                            ),
                        }
                    }
                }
                // Toast for the active runner: an auto-apply that landed for it
                // reports what was applied; otherwise a transition INTO
                // update_available points at the review flow.
                if let Some(runner) = active {
                    let id = runner.descriptor().id;
                    let check = results.iter().find(|(r, _)| *r == runner);
                    let applied = auto_applied.contains(&runner);
                    let effective = if applied {
                        STATUS_UP_TO_DATE
                    } else {
                        check.map_or(STATUS_NEVER_CHECKED, |(_, c)| c.freshness.status)
                    };
                    if applied {
                        let count =
                            check.map_or(0, |(_, c)| c.diff.as_ref().map_or(0, |d| d.added.len()));
                        let plural = if count == 1 { "" } else { "s" };
                        let mut guard = app.lock().unwrap_or_else(|e| e.into_inner());
                        guard.notify(
                            format!(
                                "Applied {count} new setting{plural} to {}'s registry automatically — the editor now follows upstream.",
                                runner.display_name()
                            ),
                            MessageKind::Info,
                        );
                    } else {
                        let newly_available = effective == STATUS_UPDATE_AVAILABLE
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
                    }
                    last = Some((id.to_string(), effective));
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

    // -- Auto-apply gating (opt-in, additive-only, built-ins only) --------

    fn setting(key: &str) -> registry_update::SettingRecord {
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

    /// Purely additive — only brand-new settings, nothing removed, changed, or
    /// renamed — is the ONLY diff shape auto-apply touches.
    #[test]
    fn additive_diffs_are_the_only_auto_apply_shape() {
        let base = registry_update::ParsedRegistry {
            settings: vec![setting("kept")],
            renamed_keys: Vec::new(),
        };
        let upstream = registry_update::ParsedRegistry {
            settings: vec![setting("kept"), setting("brand_new")],
            renamed_keys: Vec::new(),
        };
        let diff = registry_update::diff_registries(&base, &upstream);
        assert!(is_purely_additive(&diff));

        // A removal, a changed value, or a rename pair each disqualifies.
        let removed = registry_update::ParsedRegistry {
            settings: vec![],
            renamed_keys: Vec::new(),
        };
        assert!(!is_purely_additive(&registry_update::diff_registries(
            &base, &removed
        )));

        let changed = registry_update::ParsedRegistry {
            settings: vec![setting("kept")],
            renamed_keys: vec![("old".to_string(), "new".to_string())],
        };
        let upstream_changed = registry_update::ParsedRegistry {
            settings: vec![{
                let mut s = setting("kept");
                s.label = "changed".to_string();
                s
            }],
            renamed_keys: Vec::new(),
        };
        assert!(!is_purely_additive(&registry_update::diff_registries(
            &changed,
            &upstream_changed
        )));
    }

    /// An empty diff (already up to date) is NOT purely additive — there is
    /// nothing to apply, so auto-apply must skip it.
    #[test]
    fn an_empty_diff_is_not_auto_applied() {
        let parsed = registry_update::ParsedRegistry {
            settings: vec![setting("only")],
            renamed_keys: Vec::new(),
        };
        let diff = registry_update::diff_registries(&parsed, &parsed);
        assert!(diff.is_empty());
        assert!(!is_purely_additive(&diff));
    }

    /// Only the three built-ins are auto-applied; a runtime-registered layer
    /// stays manual even with a purely-additive diff.
    #[test]
    fn only_builtins_are_auto_applied() {
        for builtin in LayerId::ALL {
            assert!(
                is_builtin(builtin),
                "{} must be a built-in",
                builtin.descriptor().id
            );
        }
        crate::runtime_registry::inject_standard_test_layers();
        let runtime: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        assert!(!is_builtin(runtime));
    }
}
