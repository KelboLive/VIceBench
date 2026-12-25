//! The UNLOCKED half of the scene-layer relaunch lifecycle (see the module
//! docs on [`super::PendingCreatorRun`] / [`super::CreatorRunPhase`]).
//!
//! Every phase transition that touches the filesystem or spawns a process —
//! the data-root copy / settings swap + process spawn
//! ([`apply_relaunch_transition`]'s `Relaunch` arm), the settings-in-effect
//! file read (its `CompleteStart` arm), the restore-on-exit remove/rename
//! (its `Restore` arm), and the startup crash recovery's settings.ini
//! touches ([`apply_swap_recovery`]) — runs here, as plain functions that take
//! no `&App` at all. [`App::take_relaunch_transition`](super::App::take_relaunch_transition)
//! (locked, cheap) extracts what one of these needs; the caller runs the
//! matching function here with the global `Mutex<App>` RELEASED; then
//! [`App::commit_relaunch_outcome`](super::App::commit_relaunch_outcome)
//! (locked, cheap) applies the result. This is the same extract → unlocked
//! work → mutate idiom `crate::commands` uses throughout (see
//! `crate::commands::{extract, mutate}` and `docs/tradeoffs.md`) and the
//! checkpoint round-trip ([`crate::checkpoint::apply_checkpoint`]) already
//! uses for this exact subsystem's teleport step.
//!
//! The telemetry thread (`crate::telemetry`) is the real caller that matters:
//! it holds the lock only for [`super::App::poll_monitor_extract`] and
//! [`super::App::poll_monitor_commit`], running everything in this module
//! with the lock released in between. [`super::App::poll_monitor`] and
//! [`super::App::poll_creator_relaunch`] are synchronous convenience wrappers
//! around the exact same three steps, back to back, for direct `App`-level
//! callers (tests) where there's no `Mutex` in sight to hold open.

use std::path::{Path, PathBuf};

use crate::{
    input_macro::{CreatorSettings, Macro},
    run_record::EffectiveSettings,
    runner::LayerId,
    settings_apply, settings_ini,
};

use super::{CreatorRunPhase, MessageKind, PendingCreatorRun};

/// What [`super::App::take_relaunch_transition`] found due, with everything
/// the unlocked step below needs — extracted under a brief lock hold so the
/// actual I/O runs with it released.
pub enum RelaunchTransition {
    /// `WaitGameClose` → apply the creator's picture (if any) and relaunch.
    Relaunch {
        scene: Macro,
        runner: LayerId,
        root: PathBuf,
        creator: Option<CreatorSettings>,
        /// Whether the process watcher must be pointed at this layer's exe +
        /// caption marker for the run (decided fresh here, not at Start — see
        /// `App::take_relaunch_transition`'s doc comment).
        watcher_switch: bool,
        settings_ini_override: Option<PathBuf>,
        /// Carried through from the original [`PendingCreatorRun`] — see its
        /// own `cold_launch` doc comment.
        cold_launch: bool,
        /// See [`crate::app_config::AppConfig::start_args`].
        start_args: Option<Vec<String>>,
    },
    /// `WaitAttach` → capture the settings in effect and start the run.
    CompleteStart { pending: PendingCreatorRun },
    /// `Running`, game exited → restore the runner's settings (the watcher
    /// restore itself is `App`-owned state, applied at commit time).
    Restore { pending: PendingCreatorRun },
}

/// The result of running a [`RelaunchTransition`]'s unlocked work, for
/// [`super::App::commit_relaunch_outcome`] to apply under the lock.
pub enum RelaunchOutcome {
    /// The picture (if any) was applied and the layer launched: the new
    /// `WaitAttach` record to install, and whether the watcher needs
    /// switching.
    Relaunched {
        pending: PendingCreatorRun,
        watcher_switch: bool,
    },
    /// Applying the picture, building the launch command, or spawning the
    /// process failed. Whatever was applied before the failure has already
    /// been undone here, unlocked; `watcher_switch` says whether the caller
    /// still needs to put the (`App`-owned) watcher back.
    RelaunchFailed {
        message: String,
        watcher_switch: bool,
    },
    /// The settings-in-effect read finished (`Ok` or `Err` — a capture
    /// failure is a warning, not a fatal one, same as every other Start
    /// path); the locked commit replays the scene and builds the active run.
    CompleteStartReady {
        pending: PendingCreatorRun,
        effective_settings: Result<EffectiveSettings, String>,
    },
    /// The restore-on-exit file op finished; `warn` carries a failure
    /// message to notify, if any.
    Restored {
        pending: PendingCreatorRun,
        warn: Option<(String, MessageKind)>,
    },
}

/// One layer whose settings.ini [`super::App::take_swap_recovery_sites`]
/// decided needs checking for a crash-interrupted swap marker.
pub struct SwapRecoverySite {
    pub runner: LayerId,
    pub ini: PathBuf,
}

/// The outcome of checking one [`SwapRecoverySite`] — `Ok(true)` means a
/// marker was in flight and has been restored, `Ok(false)` means there was
/// nothing to do, matching [`settings_apply::recover_pending_swap`].
pub struct SwapRecoveryResult {
    pub runner: LayerId,
    pub outcome: Result<bool, String>,
}

/// UNLOCKED: checks every site for a crash-interrupted settings swap and
/// restores it. Real file I/O ([`settings_apply::recover_pending_swap`]) —
/// must run with the global `Mutex<App>` released.
pub fn apply_swap_recovery(sites: Vec<SwapRecoverySite>) -> Vec<SwapRecoveryResult> {
    sites
        .into_iter()
        .map(|site| SwapRecoveryResult {
            runner: site.runner,
            outcome: settings_apply::recover_pending_swap(&site.ini).map_err(|e| format!("{e:#}")),
        })
        .collect()
}

/// UNLOCKED: runs the unlocked half of whichever relaunch-lifecycle phase
/// transition `transition` describes — the data-root copy / settings swap +
/// process spawn, the settings-in-effect read, or the restore-on-exit
/// remove/rename. Must run with the global `Mutex<App>` released.
pub fn apply_relaunch_transition(transition: RelaunchTransition) -> RelaunchOutcome {
    match transition {
        RelaunchTransition::Relaunch {
            scene,
            runner,
            root,
            creator,
            watcher_switch,
            settings_ini_override,
            cold_launch,
            start_args,
        } => apply_relaunch(
            scene,
            runner,
            root,
            creator,
            watcher_switch,
            settings_ini_override,
            cold_launch,
            start_args,
        ),
        RelaunchTransition::CompleteStart { pending } => {
            // Same resolution `apply_creator_picture` used to apply the
            // picture with: the applied ini when one was applied, else the
            // layer's own settings.ini.
            let ini_path = pending
                .applied_ini
                .clone()
                .or_else(|| pending.runner.resolve_settings_ini(&pending.root));
            let effective_settings = settings_ini::capture_effective(
                pending.runner,
                ini_path.as_deref(),
                Some(pending.root.as_path()),
            )
            .map_err(|e| format!("{e:#}"));
            RelaunchOutcome::CompleteStartReady {
                pending,
                effective_settings,
            }
        }
        RelaunchTransition::Restore { pending } => {
            let warn = restore_layer_run(&pending);
            RelaunchOutcome::Restored { pending, warn }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_relaunch(
    scene: Macro,
    runner: LayerId,
    root: PathBuf,
    creator: Option<CreatorSettings>,
    watcher_switch: bool,
    settings_ini_override: Option<PathBuf>,
    cold_launch: bool,
    start_args: Option<Vec<String>>,
) -> RelaunchOutcome {
    let (applied_ini, data_root) = match creator.as_ref() {
        Some(creator) => {
            match apply_creator_picture(runner, &root, creator, settings_ini_override.as_deref()) {
                Ok((ini, data_root)) => (Some(ini), data_root),
                Err(e) => {
                    return RelaunchOutcome::RelaunchFailed {
                        message: format!("Couldn't write the settings for this run: {e:#}"),
                        watcher_switch,
                    };
                }
            }
        }
        None => (None, None),
    };
    let cmd = match crate::launch::launch_command(
        runner,
        &root,
        data_root.as_deref(),
        start_args.as_deref(),
    ) {
        Ok(c) => c,
        Err(e) => {
            // A layer that's told where the game is, when nobody knows. The
            // picture (if applied) must not be left behind with no run to
            // restore it.
            undo_applied_picture(applied_ini.as_deref(), data_root.as_deref());
            return RelaunchOutcome::RelaunchFailed {
                message: format!("Couldn't start {}: {e:#}.", runner.display_name()),
                watcher_switch,
            };
        }
    };
    if let Err(e) = crate::launch::spawn_detached(&cmd) {
        undo_applied_picture(applied_ini.as_deref(), data_root.as_deref());
        return RelaunchOutcome::RelaunchFailed {
            message: format!("Couldn't start {}: {e:#}", runner.display_name()),
            watcher_switch,
        };
    }
    RelaunchOutcome::Relaunched {
        pending: PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            phase: CreatorRunPhase::WaitAttach,
            applied_ini,
            data_root,
            restore_armed: false,
            watcher_switched: watcher_switch,
            cold_launch,
            // Armed on the first `WaitAttach` tick that sees the process
            // attached (see `App::take_relaunch_transition`), not here.
            cold_launch_settle_until: None,
            launched_at: Some(std::time::Instant::now()),
            setup_done: false,
            explained: false,
        },
        watcher_switch,
    }
}

/// Applies the creator's picture for one run and returns where it landed:
/// `(applied settings.ini, throwaway -DataRoot folder)`. VODKA/LARPCity get
/// a transient swap of their fixed settings path (no folder); larp-more-better
/// gets a throwaway copy of the runner's `data\` (the folder is returned so
/// the run launches with `-DataRoot` and it's cleaned up afterwards). On
/// failure any partial state is cleaned up here, so the caller just reports
/// the error. UNLOCKED — takes the override explicitly rather than reading
/// `App.config` (its caller has no `&App` to read from).
fn apply_creator_picture(
    runner: LayerId,
    root: &Path,
    creator: &CreatorSettings,
    settings_ini_override: Option<&Path>,
) -> anyhow::Result<(PathBuf, Option<PathBuf>)> {
    if runner.descriptor().launch.data_root && !runner.keeps_lmb_toml(root) {
        let dest = crate::launch::data_root_dest();
        match settings_apply::prepare_data_root_copy(runner, root, &dest, &creator.values) {
            Ok(ini) => Ok((ini, Some(dest))),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dest);
                Err(e)
            }
        }
    } else {
        // The override is a global pointer, so it wins when set. Otherwise
        // resolve the *scene layer's* own settings.ini — not the active
        // layer's — so the picture lands in the layer the run actually
        // launches (same resolution `CompleteStart` captures from).
        let ini = settings_ini_override
            .map(Path::to_path_buf)
            .or_else(|| runner.resolve_settings_ini(root));
        let Some(ini) = ini else {
            anyhow::bail!("couldn't resolve {}'s settings.ini", runner.display_name());
        };
        settings_apply::begin_swap(runner, &ini, &creator.values)?;
        Ok((ini, None))
    }
}

/// Best-effort cleanup for a relaunch that applied the creator's picture but
/// then failed to launch (command-build or spawn failure): undoes the
/// swap/copy so the runner's file is never left carrying the picture with no
/// run to restore it. Errors are swallowed — the caller's own failure message
/// is what reaches the user (the message slot is one-shot; see
/// `App::commit_relaunch_outcome`'s doc comment), and a swap that somehow
/// can't be undone is still covered by the startup crash recovery.
fn undo_applied_picture(applied_ini: Option<&Path>, data_root: Option<&Path>) {
    if let Some(dest) = data_root {
        let _ = std::fs::remove_dir_all(dest);
    } else if let Some(ini) = applied_ini {
        let _ = settings_apply::end_swap(ini);
    }
}

/// Puts everything a scene-layer run changed back the way it was: the
/// runner's settings (swap backup moved over / throwaway copy removed).
/// UNLOCKED — the watcher restore (an `App`-owned field) is the locked
/// caller's job. Returns a warning/error message on failure, for the caller
/// to notify; best-effort either way, since the startup crash recovery is the
/// backstop for the settings half.
fn restore_layer_run(pending: &PendingCreatorRun) -> Option<(String, MessageKind)> {
    if let Some(dest) = &pending.data_root {
        if let Err(e) = std::fs::remove_dir_all(dest) {
            return Some((
                format!(
                    "Couldn't remove the temporary settings copy {}: {e:#}",
                    dest.display()
                ),
                MessageKind::Warn,
            ));
        }
    } else if let Some(ini) = &pending.applied_ini
        && let Err(e) = settings_apply::end_swap(ini)
    {
        return Some((
            format!(
                "Couldn't put your settings back after the run: {e:#} — restart VIceBench so crash recovery runs."
            ),
            MessageKind::Error,
        ));
    }
    None
}
