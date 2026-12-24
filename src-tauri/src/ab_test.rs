//! A/B testing: prospective, controlled experiments on top of the run
//! machinery. A session pins one scene (name + content hash + starting
//! checkpoint) and the machine's settings/hardware/driver at creation time,
//! declares what varies between arms (the axis), and labels each arm. Runs
//! started while a session is active are stamped with its id and arm, and
//! [`crate::app::App::start_benchmark`] refuses — or warns about — anything
//! that would make the comparison unfair. The verdict (per-arm medians,
//! std-dev noise bands, fairness checklist, shareable summary) is computed
//! here so it's unit-testable without a running game; the frontend only
//! renders it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    hardware::HardwareInfo,
    run_record::{self, RunRecord},
    settings_ini::Values,
    store_util::{list_json, write_atomic},
};

// ── Session ──────────────────────────────────────────────────────────────

/// What the experiment varies between arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbAxis {
    /// Two different builds of the game — the exe identity is expected to
    /// differ between arms; every other setting must stay pinned.
    Build,
    /// One settings.ini setting differs (the target setting); everything
    /// else must stay pinned.
    Settings,
    /// The weather differs. VIceBench sets it.
    Weather,
    /// Anything else the person is testing (a driver, a mod, a config
    /// tweak) — no settings check beyond the pinned scene itself.
    Custom,
}

/// One arm of the experiment: a labeled variant to benchmark.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AbArm {
    /// Stable id runs are tagged with (frontend-generated, validated like
    /// run ids).
    pub arm_id: String,
    /// Human label shown in the verdict card ("Build A", "RT off", …).
    pub label: String,
    /// What VIceBench sets for it by itself: the setting's value, or the
    /// weather. `None` when the person makes the change.
    #[serde(default)]
    pub value: Option<String>,
}

/// A persisted A/B session. Everything fairness-relevant is stamped at
/// creation, so the experiment is self-documenting even if the scene or the
/// settings change later.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AbTest {
    pub id: String,
    pub axis: AbAxis,
    /// The pinned scene — runs must replay exactly this (name + hash +
    /// checkpoint) to count toward the verdict.
    pub scene_name: String,
    pub scene_macro_hash: String,
    /// `Macro::scene_fingerprint()` of the pinned scene at creation — the
    /// full comparability identity (input + route + start state), stamped
    /// alongside `scene_macro_hash`. Empty for sessions created before this
    /// field existed; comparisons fall back to the macro hash for those (see
    /// [`crate::run_record::scene_identities_match`]).
    #[serde(default)]
    pub scene_fingerprint: String,
    pub scene_starting_checkpoint: String,
    /// The settings in effect at creation; the Settings axis exempts only
    /// its `target_setting` from this pin.
    pub settings_snapshot: Values,
    /// The machine the session was created on — drift here is a fairness
    /// warning at capture time and a flagged check in the verdict.
    pub hardware: HardwareInfo,
    pub driver_version: Option<String>,
    pub arms: Vec<AbArm>,
    /// Which arm the deltas are measured against.
    pub control_arm_id: String,
    /// How many runs per arm the person intends to take — the verdict notes
    /// arms that haven't reached it yet.
    pub repetitions: u32,
    pub created_at: String,
    /// Settings-axis only: the one setting allowed to differ between arms.
    #[serde(default)]
    pub target_setting: Option<String>,
    /// The weather every run gets, when it isn't the scene's own.
    #[serde(default)]
    pub weather: Option<String>,
}

impl AbTest {
    /// Whether VIceBench can do all of its runs without anyone's help.
    pub fn by_itself(&self) -> bool {
        self.arms.iter().all(|arm| arm.value.is_some())
    }
}

/// The runs `tests` still need, `left` of each arm, as a queue. Tests that only
/// differ in their weather go side by side: a new value takes a new launch of the
/// game, and new weather doesn't.
pub fn passes(
    tests: &[AbTest],
    left: impl Fn(&AbTest, &AbArm) -> usize,
) -> std::collections::VecDeque<crate::app::SuiteEntry> {
    let mut queue = std::collections::VecDeque::new();
    let most = tests.iter().map(|t| t.arms.len()).max().unwrap_or(0);
    for i in 0..most {
        for test in tests {
            let Some(arm) = test.arms.get(i) else {
                continue;
            };
            let entry = crate::app::SuiteEntry {
                scene_name: test.scene_name.clone(),
                weather: match test.axis {
                    AbAxis::Weather => arm.value.clone(),
                    _ => test.weather.clone(),
                },
                sweep_setting: match test.axis {
                    AbAxis::Settings => test.target_setting.clone().zip(arm.value.clone()),
                    _ => None,
                },
                counts_for: Some(ActiveAb {
                    test_id: test.id.clone(),
                    arm_id: arm.arm_id.clone(),
                }),
            };
            queue.extend(std::iter::repeat_n(entry, left(test, arm)));
        }
    }
    queue
}

/// Which arm the next runs belong to. Lives on `App` and persists across
/// runs until cleared or its test is deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveAb {
    pub test_id: String,
    pub arm_id: String,
}

// ── Store ────────────────────────────────────────────────────────────────

/// A filesystem- and sort-friendly A/B id: `2026-12-17_140512_build-compare`.
/// Same shape as [`run_record::make_run_id`], so the same id rules apply —
/// the slug and the stamp/slug join are the shared seams in `run_record`,
/// pinned by frontend/src/test-vectors/demo-vectors.json.
pub fn make_ab_id(scene_name: &str) -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    run_record::build_run_id(&stamp, &run_record::run_id_slug(scene_name))
}

/// One A/B test per folder, holding its `ab.json` — same layout discipline
/// as [`run_record::RunStore`]: ids go through the same validation
/// chokepoint ([`run_record::validate_run_id`]), so a crafted id can't
/// escape the store root on load or delete.
#[derive(Clone)]
pub struct AbTestStore {
    root: PathBuf,
}

impl AbTestStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The folder for one test, refusing an id that could escape the store
    /// root. This is the single path-building chokepoint every load/save/
    /// delete goes through.
    fn test_dir(&self, id: &str) -> Result<PathBuf> {
        run_record::validate_run_id(id).map_err(anyhow::Error::msg)?;
        Ok(self.root.join(id))
    }

    pub fn save(&self, test: &AbTest) -> Result<PathBuf> {
        let dir = self.test_dir(&test.id)?;
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        write_atomic(
            &dir.join("ab.json"),
            serde_json::to_string_pretty(test)?.as_bytes(),
        )?;
        Ok(dir)
    }

    /// Every test, newest first. Cheap: reads only `ab.json` per folder.
    /// Equivalent to [`Self::list_with_failures`] without the failure count,
    /// for callers that don't need to report it.
    pub fn list(&self) -> Vec<AbTest> {
        self.list_with_failures().0
    }

    /// Like [`Self::list`], but also reports how many session folders exist
    /// with an `ab.json` that couldn't be read or parsed — a crash mid-write
    /// before `save` used [`write_atomic`], or a hand-edited file. A folder
    /// with no `ab.json` at all is not a failure (the store root may hold
    /// stray folders); only one that exists and is unreadable/unparseable
    /// counts, so a caller can tell "no sessions yet" apart from "something
    /// is corrupt and needs attention".
    pub fn list_with_failures(&self) -> (Vec<AbTest>, usize) {
        let (mut tests, failed) = list_json::<AbTest>(&self.root, "ab.json");
        tests.sort_by(|a: &AbTest, b: &AbTest| b.created_at.cmp(&a.created_at));
        (tests, failed)
    }

    /// Like [`Self::load`], but tells the failures apart: `Ok(None)` means
    /// there is no session (folder or `ab.json` absent — deleted or never
    /// created), `Err(_)` means the session exists but its `ab.json` can't
    /// be read or parsed (a crash mid-write before `save` used
    /// [`write_atomic`], or a hand-edited file). Callers that would report
    /// "doesn't exist" use this so corruption isn't misreported as absence.
    pub fn load_result(&self, id: &str) -> Result<Option<AbTest>, String> {
        let dir = self
            .test_dir(id)
            .map_err(|e| format!("The test {id} can't be located: {e:#}"))?;
        let path = dir.join("ab.json");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("The test {id}'s ab.json can't be read: {e}"))?;
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("The test {id}'s ab.json is corrupt: {e}"))
    }

    /// Test-only convenience: the session, or `None` if absent or corrupt.
    /// Production callers use [`Self::load_result`] (they report corruption).
    pub fn load(&self, id: &str) -> Option<AbTest> {
        self.load_result(id).ok().flatten()
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        std::fs::remove_dir_all(self.test_dir(id)?).context("deleting A/B test folder")
    }
}

// ── Verdict ──────────────────────────────────────────────────────────────

/// The noise-band call for one arm's avg-FPS delta vs the control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum VerdictCall {
    /// The control arm itself — there's nothing to call.
    Control,
    /// The arm's median avg-FPS differs from the control's by more than the
    /// combined run-to-run noise band (the two arms' std devs in quadrature):
    /// the difference is likely real, not run-to-run noise.
    LikelyReal,
    /// The difference is within the combined run-to-run noise band.
    WithinNoise,
    /// No runs recorded for this arm (or none for the control yet), or either
    /// arm is below the minimum runs a noise-band call needs — no call is
    /// possible.
    InsufficientData,
}

/// One arm's aggregated numbers across its eligible runs.
#[derive(Clone, Debug, Serialize)]
pub struct ArmSummary {
    pub arm_id: String,
    pub label: String,
    pub is_control: bool,
    pub run_count: usize,
    /// Median avg-FPS across the arm's runs — the headline number.
    pub avg_fps_median: f64,
    /// The arm's observed avg-FPS range (min–max across runs) — descriptive
    /// only; the verdict's noise band comes from the runs' std dev, not this
    /// range (a range grows as runs accumulate, a std dev doesn't).
    pub avg_fps_min: f64,
    pub avg_fps_max: f64,
    pub low_1pct_median: f64,
    pub frame_ms_p95_median: f64,
    pub hitch_count_median: f64,
    /// True when the arm hasn't reached the session's `repetitions` yet.
    pub below_repetitions: bool,
}

/// One arm's delta vs the control, with its noise-band call.
#[derive(Clone, Debug, Serialize)]
pub struct ArmDelta {
    pub arm_id: String,
    pub label: String,
    pub is_control: bool,
    pub avg_fps_delta: f64,
    /// The delta as a percentage of the control's median (0 when the
    /// control has no runs — there's nothing to divide by).
    pub avg_fps_delta_pct: f64,
    pub low_1pct_delta: f64,
    pub frame_ms_p95_delta: f64,
    pub call: VerdictCall,
    /// Two-tailed Welch's t-test p-value for this arm's avg-FPS delta vs the
    /// control — `None` until both arms have reached `need` runs (the same
    /// floor the noise-band call waits for), mirroring `call`'s own gating.
    pub p_value: Option<f64>,
    /// Lower/upper bound of the `WELCH_CONFIDENCE`-level confidence interval
    /// for the avg-FPS delta (same sign convention as `avg_fps_delta`:
    /// arm minus control). `None` under the same gating as `p_value`.
    pub avg_fps_ci_low: Option<f64>,
    pub avg_fps_ci_high: Option<f64>,
    /// A one-line, shareable summary of the call.
    pub summary: String,
}

/// One line of the fairness checklist.
#[derive(Clone, Debug, Serialize)]
pub struct FairnessItem {
    pub ok: bool,
    pub label: String,
    pub detail: String,
}

/// Everything the verdict card renders, computed from the session and the
/// runs tagged with it. Pure: no game, no I/O — unit-tested below.
#[derive(Clone, Debug, Serialize)]
pub struct AbVerdict {
    pub test_id: String,
    pub axis: AbAxis,
    pub scene_name: String,
    pub control_arm_id: String,
    pub repetitions: u32,
    pub fairness: Vec<FairnessItem>,
    pub arms: Vec<ArmSummary>,
    pub deltas: Vec<ArmDelta>,
    /// The overall shareable line for the card's header.
    pub summary: String,
}

/// Median of a slice (even lengths average the middle two). Empty → 0.0.
fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Keys whose values differ between two settings snapshots, ignoring one
/// key (the Settings axis's target setting). Sorted, for stable messages.
/// `pub(crate)` so the capture-time fairness check in `App::start_benchmark`
/// uses the exact same diff rule as the verdict.
pub(crate) fn settings_diff(a: &Values, b: &Values, ignore: Option<&str>) -> Vec<String> {
    let keys: BTreeSet<&str> = a
        .keys()
        .map(String::as_str)
        .chain(b.keys().map(String::as_str))
        .collect();
    keys.into_iter()
        .filter(|k| ignore != Some(*k))
        .filter(|k| a.get(*k) != b.get(*k))
        .map(str::to_string)
        .collect()
}

/// Minimum runs per arm before the verdict will make a call, regardless of
/// the session's `repetitions`: a Bessel-corrected std dev from fewer than
/// three runs is too noisy to justify a LikelyReal/WithinNoise call, and a
/// single run has no band at all. `pub(crate)` so the regression watch
/// ([`crate::watch`]) gates its drift call on the same minimum.
pub(crate) const MIN_RUNS_PER_ARM: usize = 3;

/// Combined run-to-run noise band for a delta: the two arms' avg-FPS std
/// devs combined in quadrature — the std dev of the difference of two
/// independent sample means, left unnormalized by n so the band stays
/// conservative at small sample sizes. Unlike a min–max range (which grows
/// ~σ√(2 ln n) as runs accumulate), this is a consistent estimate of the
/// noise, so the verdict doesn't drift backwards as data piles up.
/// `pub(crate)` so the regression watch ([`crate::watch`]) bands its drift
/// verdict with the exact same shape instead of a second copy of the formula.
pub(crate) fn noise_band(a_std: f64, b_std: f64) -> f64 {
    (a_std * a_std + b_std * b_std).sqrt()
}

// ── Welch's t-test ───────────────────────────────────────────────────────
//
// The noise-band call above is a binary, unstated-confidence threshold: it
// doesn't say *how* confident the call is, and (being built from each arm's
// own std dev combined in quadrature) it doesn't correctly discount a small
// sample the way a proper significance test does. Welch's t-test adds that:
// unlike a pooled-variance (Student's) t-test, it doesn't assume the two
// arms have equal variance or equal sample size — exactly the shape of two
// independently-collected arms of a benchmark — so it's the right tool here
// rather than the simpler pooled test. It's additive: the noise-band call
// stays the primary pass/fail, this layers a p-value and a confidence
// interval for the delta on top of it. No stats crate is pulled in; the
// incomplete-beta-based t-distribution code below is the standard
// Numerical-Recipes-style construction, mirrored bit-for-bit in
// `verdict.ts` (`incompleteBeta`/`welchTTest`) and pinned by the same shared
// test vectors as the rest of this module.

/// Confidence level for the interval returned alongside each delta's p-value
/// — the conventional default. `pub(crate)` so tests can assert against it
/// without duplicating the literal.
pub(crate) const WELCH_CONFIDENCE: f64 = 0.95;

/// Lanczos approximation of ln(Γ(x)), g=7, 9 terms — the standard constants
/// used throughout the Numerical-Recipes family of incomplete-beta
/// implementations. Only called with positive arguments here (`a`, `b`,
/// `a + b` from the incomplete beta below are always > 0).
fn ln_gamma(x: f64) -> f64 {
    const LANCZOS_G: f64 = 7.0;
    const COEFFS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_312e-7,
    ];
    if x < 0.5 {
        // Reflection formula — unused in this module (all callers pass
        // x >= 0.5) but kept for the function to be a correct ln_gamma.
        (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x)
    } else {
        let x = x - 1.0;
        let t = x + LANCZOS_G + 0.5;
        let mut acc = COEFFS[0];
        for (i, c) in COEFFS.iter().enumerate().skip(1) {
            acc += c / (x + i as f64);
        }
        0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + acc.ln()
    }
}

/// Continued-fraction evaluation used by the regularized incomplete beta
/// function (Numerical Recipes `betacf`), via Lentz's algorithm.
fn betacf(x: f64, a: f64, b: f64) -> f64 {
    const MAX_ITERS: usize = 200;
    const EPS: f64 = 3.0e-14;
    const FP_MIN: f64 = 1.0e-300;

    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < FP_MIN {
        d = FP_MIN;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=MAX_ITERS {
        let mf = m as f64;
        let m2 = 2.0 * mf;

        let aa = mf * (b - mf) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < FP_MIN {
            d = FP_MIN;
        }
        c = 1.0 + aa / c;
        if c.abs() < FP_MIN {
            c = FP_MIN;
        }
        d = 1.0 / d;
        h *= d * c;

        let aa = -(a + mf) * (qab + mf) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < FP_MIN {
            d = FP_MIN;
        }
        c = 1.0 + aa / c;
        if c.abs() < FP_MIN {
            c = FP_MIN;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;

        if (del - 1.0).abs() < EPS {
            break;
        }
    }
    h
}

/// Regularized incomplete beta function `I_x(a, b)`, via the continued
/// fraction above (Numerical Recipes §6.4), used below to get a Student's t
/// two-tailed p-value without a stats dependency.
fn incomplete_beta(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    let front = ln_front.exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        front * betacf(x, a, b) / a
    } else {
        1.0 - front * betacf(1.0 - x, b, a) / b
    }
}

/// Two-tailed p-value for a Student's t statistic with `df` degrees of
/// freedom: `P(|T| > |t|)`, via the closed-form `I_{df/(df+t²)}(df/2, 1/2)`
/// identity, so no separate CDF/quantile split is needed.
fn t_two_tailed_p(t: f64, df: f64) -> f64 {
    if df <= 0.0 {
        return 1.0;
    }
    let x = df / (df + t * t);
    incomplete_beta(x, df / 2.0, 0.5).clamp(0.0, 1.0)
}

/// The critical t-value for a two-tailed test at significance `alpha` with
/// `df` degrees of freedom, found by bisecting `t_two_tailed_p` (monotonic
/// decreasing in `t` for `t >= 0`) — avoids a separate quantile-function
/// implementation.
fn t_critical(df: f64, alpha: f64) -> f64 {
    if df <= 0.0 {
        return f64::INFINITY;
    }
    let mut lo = 0.0_f64;
    let mut hi = 1.0e4_f64;
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if t_two_tailed_p(mid, df) > alpha {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Welch's t-test result for one arm's delta vs the control: the two-tailed
/// p-value and a confidence interval for the mean difference (`b`'s mean
/// minus `a`'s), at `confidence` (e.g. `0.95`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WelchResult {
    pub p_value: f64,
    pub ci_low: f64,
    pub ci_high: f64,
}

/// Welch's t-test for two independent samples, not assuming equal variance
/// or equal sample size (unlike a pooled-variance Student's t-test) — the
/// right tool for two arms collected with potentially different run counts
/// and different run-to-run spread. `None` when either sample has fewer
/// than 2 values (no sample variance to estimate from).
pub(crate) fn welch_t_test(a: &[f64], b: &[f64], confidence: f64) -> Option<WelchResult> {
    let na = a.len();
    let nb = b.len();
    if na < 2 || nb < 2 {
        return None;
    }
    let na_f = na as f64;
    let nb_f = nb as f64;
    let mean_a = a.iter().sum::<f64>() / na_f;
    let mean_b = b.iter().sum::<f64>() / nb_f;
    let var_a = a.iter().map(|v| (v - mean_a).powi(2)).sum::<f64>() / (na_f - 1.0);
    let var_b = b.iter().map(|v| (v - mean_b).powi(2)).sum::<f64>() / (nb_f - 1.0);
    let se_a2 = var_a / na_f;
    let se_b2 = var_b / nb_f;
    let se = (se_a2 + se_b2).sqrt();
    let delta = mean_b - mean_a;

    if se == 0.0 {
        // Both samples are perfectly flat (zero variance): no evidence of a
        // difference beyond the point estimate itself, so the test can't
        // reject — p = 1, and the interval collapses to the point estimate.
        return Some(WelchResult {
            p_value: 1.0,
            ci_low: delta,
            ci_high: delta,
        });
    }

    let t = delta / se;
    // Welch–Satterthwaite degrees of freedom.
    let df =
        (se_a2 + se_b2).powi(2) / (se_a2.powi(2) / (na_f - 1.0) + se_b2.powi(2) / (nb_f - 1.0));
    let p_value = t_two_tailed_p(t, df);
    let margin = t_critical(df, 1.0 - confidence) * se;
    Some(WelchResult {
        p_value,
        ci_low: delta - margin,
        ci_high: delta + margin,
    })
}

/// How many runs each arm of `test` still needs. One that doesn't count (something
/// else was busy on the PC, say) has to be made up for.
pub fn runs_left(test: &AbTest, runs: &[RunRecord]) -> Vec<(String, usize)> {
    compute_verdict(test, runs)
        .arms
        .into_iter()
        .map(|arm| {
            let left = (test.repetitions as usize).saturating_sub(arm.run_count);
            (arm.arm_id, left)
        })
        .collect()
}

/// Computes the verdict for one session from all known runs. Runs tagged
/// with this test id but replaying a different scene (or, on the Settings
/// axis, differing outside the target setting), or flagged as contaminated
/// by background load, are excluded from the aggregation and flagged in the
/// fairness checklist; hardware/driver drift is flagged but doesn't exclude
/// (it's a warning-level check, mirroring capture time).
pub fn compute_verdict(test: &AbTest, runs: &[RunRecord]) -> AbVerdict {
    let tagged: Vec<&RunRecord> = runs
        .iter()
        .filter(|r| r.ab_test_id.as_deref() == Some(test.id.as_str()))
        .collect();

    // Runs that count toward the aggregation: same scene (name + identity +
    // checkpoint), and — Settings axis only — no settings diff outside the
    // target setting.
    let eligible = tagged
        .iter()
        .filter(|r| {
            r.scene_name == test.scene_name
                && run_record::scene_identities_match(
                    &r.scene_macro_hash,
                    &r.scene_fingerprint,
                    &test.scene_macro_hash,
                    &test.scene_fingerprint,
                )
                && r.scene_starting_checkpoint == test.scene_starting_checkpoint
        })
        .filter(|r| match test.axis {
            AbAxis::Settings => settings_diff(
                &r.settings_snapshot,
                &test.settings_snapshot,
                test.target_setting.as_deref(),
            )
            .is_empty(),
            _ => true,
        })
        // Contamination gate: a run flagged as contaminated by background
        // load was measured while the game competed for resources, so its
        // stats are unreliable — excluded from the aggregation and surfaced
        // in the fairness checklist's Background item below.
        .filter(|r| !r.contaminated)
        .collect::<Vec<_>>();

    // ── Fairness checklist ───────────────────────────────────────────────
    let mut fairness: Vec<FairnessItem> = Vec::new();

    if tagged.is_empty() {
        fairness.push(FairnessItem {
            ok: true,
            label: "Scene".to_string(),
            detail: "No runs recorded yet.".to_string(),
        });
        fairness.push(FairnessItem {
            ok: true,
            label: "Settings".to_string(),
            detail: "No runs recorded yet.".to_string(),
        });
        fairness.push(FairnessItem {
            ok: true,
            label: "Hardware".to_string(),
            detail: "No runs recorded yet.".to_string(),
        });
        fairness.push(FairnessItem {
            ok: true,
            label: "Driver".to_string(),
            detail: "No runs recorded yet.".to_string(),
        });
        fairness.push(FairnessItem {
            ok: true,
            label: "Background".to_string(),
            detail: "No runs recorded yet.".to_string(),
        });
    } else {
        // Scene: name + identity + starting checkpoint must all match.
        let scene_bad: Vec<String> = tagged
            .iter()
            .filter(|r| {
                r.scene_name != test.scene_name
                    || !run_record::scene_identities_match(
                        &r.scene_macro_hash,
                        &r.scene_fingerprint,
                        &test.scene_macro_hash,
                        &test.scene_fingerprint,
                    )
                    || r.scene_starting_checkpoint != test.scene_starting_checkpoint
            })
            .map(|r| r.id.clone())
            .collect();
        fairness.push(FairnessItem {
            ok: scene_bad.is_empty(),
            label: "Scene".to_string(),
            detail: if scene_bad.is_empty() {
                format!("All {} run(s) replay the pinned scene.", tagged.len())
            } else {
                format!(
                    "{} run(s) replay a different scene or checkpoint and are excluded: {}.",
                    scene_bad.len(),
                    scene_bad.join(", ")
                )
            },
        });

        // Settings: axis-dependent (see module docs). Build axis flags any
        // diff without excluding; Custom axis doesn't check.
        match test.axis {
            AbAxis::Custom => {}
            AbAxis::Settings => {
                let mut details: Vec<String> = Vec::new();
                for r in &tagged {
                    let diff = settings_diff(
                        &r.settings_snapshot,
                        &test.settings_snapshot,
                        test.target_setting.as_deref(),
                    );
                    if !diff.is_empty() {
                        details.push(format!("{} ({})", r.id, diff.join(", ")));
                    }
                }
                fairness.push(FairnessItem {
                    ok: details.is_empty(),
                    label: "Settings".to_string(),
                    detail: if details.is_empty() {
                        format!(
                            "All runs match the pinned settings{}.",
                            test.target_setting
                                .as_deref()
                                .map(|t| format!(" except the target \"{t}\""))
                                .unwrap_or_default()
                        )
                    } else {
                        format!(
                            "Run(s) differ outside the target setting and are excluded: {}.",
                            details.join("; ")
                        )
                    },
                });
            }
            AbAxis::Build | AbAxis::Weather => {
                let mut details: Vec<String> = Vec::new();
                for r in &tagged {
                    let diff = settings_diff(&r.settings_snapshot, &test.settings_snapshot, None);
                    if !diff.is_empty() {
                        details.push(format!("{} ({})", r.id, diff.join(", ")));
                    }
                }
                fairness.push(FairnessItem {
                    ok: details.is_empty(),
                    label: "Settings".to_string(),
                    detail: if details.is_empty() {
                        "All runs match the pinned settings.".to_string()
                    } else {
                        format!(
                            "Run(s) carry settings drift (only a warning here): {}.",
                            details.join("; ")
                        )
                    },
                });
            }
        }

        // Hardware: CPU/GPU name drift is warn-level.
        let hw_bad: Vec<String> = tagged
            .iter()
            .filter(|r| {
                r.hardware.cpu_name != test.hardware.cpu_name
                    || r.hardware.gpu_name != test.hardware.gpu_name
            })
            .map(|r| r.id.clone())
            .collect();
        fairness.push(FairnessItem {
            ok: hw_bad.is_empty(),
            label: "Hardware".to_string(),
            detail: if hw_bad.is_empty() {
                "All runs were taken on the pinned machine.".to_string()
            } else {
                format!(
                    "Run(s) {} were taken on different hardware (warn-level).",
                    hw_bad.join(", ")
                )
            },
        });

        // Driver: version drift is warn-level.
        let drv_bad: Vec<String> = tagged
            .iter()
            .filter(|r| r.driver_version != test.driver_version)
            .map(|r| r.id.clone())
            .collect();
        fairness.push(FairnessItem {
            ok: drv_bad.is_empty(),
            label: "Driver".to_string(),
            detail: if drv_bad.is_empty() {
                "All runs report the pinned driver version.".to_string()
            } else {
                format!(
                    "Run(s) {} report a different driver version (warn-level).",
                    drv_bad.join(", ")
                )
            },
        });

        // Background: runs contaminated by background load are excluded from
        // the aggregation (the game was competing for resources, so the run's
        // stats are unreliable). Unlike hardware/driver drift, this excludes.
        let bg_bad: Vec<String> = tagged
            .iter()
            .filter(|r| r.contaminated)
            .map(|r| r.id.clone())
            .collect();
        fairness.push(FairnessItem {
            ok: bg_bad.is_empty(),
            label: "Background".to_string(),
            detail: if bg_bad.is_empty() {
                format!(
                    "All {} run(s) were recorded under clean background load.",
                    tagged.len()
                )
            } else {
                format!(
                    "{} run(s) were contaminated by background load and are excluded: {}.",
                    bg_bad.len(),
                    bg_bad.join(", ")
                )
            },
        });
    }

    // ── Per-arm aggregation ──────────────────────────────────────────────
    // Each arm carries its Bessel-corrected avg-FPS std dev alongside the
    // serialized summary: the verdict's noise band is built from it, while
    // the min–max spread stays on the wire as descriptive range only.
    let arm_stats: Vec<(ArmSummary, f64, Vec<f64>)> = test
        .arms
        .iter()
        .map(|arm| {
            let mine = eligible
                .iter()
                .filter(|r| r.arm_id.as_deref() == Some(arm.arm_id.as_str()))
                .collect::<Vec<_>>();
            let avg: Vec<f64> = mine.iter().map(|r| r.stats.avg_fps).collect();
            let low: Vec<f64> = mine.iter().map(|r| r.stats.low_1pct_fps).collect();
            let p95: Vec<f64> = mine.iter().map(|r| r.stats.frame_ms_p95).collect();
            let hitches: Vec<f64> = mine.iter().map(|r| r.stats.hitch_count as f64).collect();
            let summary = ArmSummary {
                arm_id: arm.arm_id.clone(),
                label: arm.label.clone(),
                is_control: arm.arm_id == test.control_arm_id,
                run_count: mine.len(),
                avg_fps_median: median(&avg),
                avg_fps_min: if avg.is_empty() {
                    0.0
                } else {
                    avg.iter().cloned().fold(f64::INFINITY, f64::min)
                },
                avg_fps_max: if avg.is_empty() {
                    0.0
                } else {
                    avg.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                },
                low_1pct_median: median(&low),
                frame_ms_p95_median: median(&p95),
                hitch_count_median: median(&hitches),
                below_repetitions: (mine.len() as u32) < test.repetitions,
            };
            let std_dev = crate::repeatability::metric_variance(&avg).std_dev;
            (summary, std_dev, avg)
        })
        .collect();
    let arms: Vec<ArmSummary> = arm_stats.iter().map(|(s, _, _)| s.clone()).collect();

    // ── Deltas vs the control + noise-band calls ─────────────────────────
    // A call needs both arms at max(repetitions, MIN_RUNS_PER_ARM) runs:
    // below that the std-dev band is too noisy to trust, and a single run
    // has no band at all — so the delta stays InsufficientData instead of
    // being called LikelyReal on one sample.
    let need = (test.repetitions as usize).max(MIN_RUNS_PER_ARM);
    let control = arm_stats.iter().find(|(s, _, _)| s.is_control);
    let mut deltas: Vec<ArmDelta> = Vec::new();
    for (arm, arm_std, arm_avg) in &arm_stats {
        if arm.is_control {
            deltas.push(ArmDelta {
                arm_id: arm.arm_id.clone(),
                label: arm.label.clone(),
                is_control: true,
                avg_fps_delta: 0.0,
                avg_fps_delta_pct: 0.0,
                low_1pct_delta: 0.0,
                frame_ms_p95_delta: 0.0,
                call: VerdictCall::Control,
                p_value: None,
                avg_fps_ci_low: None,
                avg_fps_ci_high: None,
                summary: "Control arm — the baseline every delta is measured against.".to_string(),
            });
            continue;
        }
        let (call, avg_delta, pct, low_delta, p95_delta, welch, summary) = match (
            control,
            arm.run_count,
        ) {
            (Some((c, _, _)), n) if c.run_count == 0 || n == 0 => (
                VerdictCall::InsufficientData,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                if n == 0 {
                    "No runs recorded for this arm yet.".to_string()
                } else {
                    "The control arm has no runs yet — nothing to compare against.".to_string()
                },
            ),
            (Some((c, _, _)), n) if c.run_count < need || n < need => (
                VerdictCall::InsufficientData,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                if n < need {
                    format!(
                        "Only {n} of {need} runs collected for this arm — keep collecting before a call."
                    )
                } else {
                    format!(
                        "The control arm has only {} of {need} runs — keep collecting before a call.",
                        c.run_count
                    )
                },
            ),
            (Some((c, c_std, c_avg)), _) => {
                let delta = arm.avg_fps_median - c.avg_fps_median;
                let pct = if c.avg_fps_median > 0.0 {
                    delta / c.avg_fps_median * 100.0
                } else {
                    0.0
                };
                let low = arm.low_1pct_median - c.low_1pct_median;
                let p95 = arm.frame_ms_p95_median - c.frame_ms_p95_median;
                let band = noise_band(*arm_std, *c_std);
                // Welch's t-test on the two arms' raw avg-FPS samples —
                // additive rigor alongside (not replacing) the noise-band
                // call: a p-value and a confidence interval for the mean
                // delta, correctly discounting unequal variance/sample
                // size between arms instead of assuming either is equal.
                let welch = welch_t_test(c_avg, arm_avg, WELCH_CONFIDENCE);
                if delta.abs() > band {
                    (
                        VerdictCall::LikelyReal,
                        delta,
                        pct,
                        low,
                        p95,
                        welch,
                        format!(
                            "{} vs {}: {:+.1} avg FPS ({:+.1}%) — likely real (beyond the ±{:.1} FPS noise band).",
                            arm.label, c.label, delta, pct, band
                        ),
                    )
                } else {
                    (
                        VerdictCall::WithinNoise,
                        delta,
                        pct,
                        low,
                        p95,
                        welch,
                        format!(
                            "{} vs {}: {:+.1} avg FPS ({:+.1}%) — within noise (±{:.1} FPS band).",
                            arm.label, c.label, delta, pct, band
                        ),
                    )
                }
            }
            (None, _) => (
                VerdictCall::InsufficientData,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                "No control arm in this session — add one to get deltas.".to_string(),
            ),
        };
        deltas.push(ArmDelta {
            arm_id: arm.arm_id.clone(),
            label: arm.label.clone(),
            is_control: false,
            avg_fps_delta: avg_delta,
            avg_fps_delta_pct: pct,
            low_1pct_delta: low_delta,
            frame_ms_p95_delta: p95_delta,
            call,
            p_value: welch.map(|w| w.p_value),
            avg_fps_ci_low: welch.map(|w| w.ci_low),
            avg_fps_ci_high: welch.map(|w| w.ci_high),
            summary,
        });
    }

    // ── Overall summary line ─────────────────────────────────────────────
    let summary = if tagged.is_empty() {
        "No runs recorded for this session yet.".to_string()
    } else if deltas.iter().any(|d| d.call == VerdictCall::LikelyReal) {
        "At least one arm differs beyond run-to-run noise.".to_string()
    } else if deltas.iter().any(|d| d.call == VerdictCall::WithinNoise) {
        "No arm differs beyond run-to-run noise yet.".to_string()
    } else {
        "Not enough runs yet for a call — keep collecting.".to_string()
    };

    AbVerdict {
        test_id: test.id.clone(),
        axis: test.axis,
        scene_name: test.scene_name.clone(),
        control_arm_id: test.control_arm_id.clone(),
        repetitions: test.repetitions,
        fairness,
        arms,
        deltas,
        summary,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{
        AbArm, AbAxis, AbTest, AbTestStore, WELCH_CONFIDENCE, compute_verdict, make_ab_id, median,
        settings_diff, welch_t_test,
    };
    use crate::build_identity::BuildIdentity;
    use crate::hardware::HardwareInfo;
    use crate::metrics::FrameSourceKind;
    use crate::run_record::Stats;
    use crate::runner::LayerId;

    fn hardware() -> HardwareInfo {
        HardwareInfo {
            cpu_name: "Test CPU".to_string(),
            logical_cores: 16,
            physical_cores: 8,
            ram_total_mb: 32768.0,
            os: "Windows 11".to_string(),
            gpu_name: "Test GPU".to_string(),
            gpu_vram_total_mb: 16384.0,
            tool_version: "1.0".to_string(),
        }
    }

    /// A run tagged with the session and arm, with the given avg-FPS and
    /// spread endpoints (min/max are the same value here unless overridden).
    fn tagged_run(
        test: &AbTest,
        arm_id: &str,
        avg_fps: f64,
        min_fps: f64,
        max_fps: f64,
    ) -> crate::run_record::RunRecord {
        crate::run_record::RunRecord {
            id: format!("2026-12-17_120000_{arm_id}"),
            scene_name: test.scene_name.clone(),
            scene_starting_checkpoint: test.scene_starting_checkpoint.clone(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: test.scene_macro_hash.clone(),
            scene_fingerprint: test.scene_fingerprint.clone(),
            runner: Some(LayerId::VODKA),
            started_at: "2026-12-17T12:00:00-05:00".to_string(),
            duration_s: 60.0,
            frame_source: Some(FrameSourceKind::PresentMon),
            target_exe: "game_scarlett_master.exe".to_string(),
            build: BuildIdentity {
                git_describe: None,
                git_commit: None,
                git_dirty: false,
                exe_blake3: None,
                exe_size_bytes: None,
                exe_modified: None,
                label: None,
            },
            hardware: hardware(),
            driver_version: test.driver_version.clone(),
            settings_snapshot: test.settings_snapshot.clone(),
            effective_settings: None,
            ran_with_creator_settings: false,
            launch_summary: None,
            stats: Stats {
                sample_count: 600,
                duration_s: 60.0,
                avg_fps,
                min_fps,
                max_fps,
                low_1pct_fps: avg_fps * 0.7,
                low_0_1pct_fps: avg_fps * 0.6,
                frame_ms_p50: 1000.0 / avg_fps,
                frame_ms_p95: 1000.0 / avg_fps * 1.4,
                frame_ms_p99: 1000.0 / avg_fps * 1.6,
                avg_cpu_process_percent: 30.0,
                peak_cpu_process_percent: 55.0,
                avg_cpu_system_percent: 10.0,
                avg_vram_mb: 8000.0,
                peak_vram_mb: 9000.0,
                vram_budget_mb: Some(9000.0),
                vram_available: true,
                avg_ram_process_mb: 4000.0,
                peak_ram_process_mb: 5000.0,
                hitch_count: 2,
                hitch_total_extra_ms: 30.0,
                worst_hitch_ms: 15.0,
                gpu: crate::run_record::GpuStatsSummary::default(),
                bottleneck: crate::run_record::BottleneckSummary::default(),
            },
            ab_test_id: Some(test.id.clone()),
            arm_id: Some(arm_id.to_string()),
            matrix_weather: None,
            contaminated: false,
            background_stats: None,
            low_pct_history: Vec::new(),
        }
    }

    fn session(axis: AbAxis) -> AbTest {
        AbTest {
            id: "2026-12-17_120000_build-compare".to_string(),
            axis,
            scene_name: "Downtown Drive".to_string(),
            scene_macro_hash: "9f2c7ab1".to_string(),
            // Empty: the session helper predates fingerprints, so the verdict
            // tests exercise the content-hash fallback path. The strict
            // fingerprint path gets its own test below.
            scene_fingerprint: String::new(),
            scene_starting_checkpoint: "Downtown bookmark".to_string(),
            settings_snapshot: std::collections::BTreeMap::from([
                ("resolution".to_string(), "1920x1080".to_string()),
                ("shadow_quality".to_string(), "high".to_string()),
            ]),
            hardware: hardware(),
            driver_version: Some("GeForce 566.36".to_string()),
            arms: vec![
                AbArm {
                    arm_id: "a".to_string(),
                    label: "Build A".to_string(),
                    value: None,
                },
                AbArm {
                    arm_id: "b".to_string(),
                    label: "Build B".to_string(),
                    value: None,
                },
            ],
            control_arm_id: "a".to_string(),
            repetitions: 2,
            created_at: "2026-12-17T12:00:00-05:00".to_string(),
            target_setting: None,
            weather: None,
        }
    }

    #[test]
    fn median_handles_odd_and_even_lengths() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[1.0, 3.0, 2.0]), 2.0);
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 2.5);
    }

    /// Small tolerance for comparing against values independently computed
    /// with `scipy.stats.ttest_ind` (and, for the interval, `scipy.stats.t.ppf`)
    /// — our incomplete-beta/bisection implementation doesn't match scipy's
    /// to full double precision, but should agree to several significant
    /// figures.
    fn near_scipy(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn welch_known_significant_case() {
        // Two clearly separated, equal-variance, equal-n samples — the
        // textbook case a difference-in-means test exists for.
        let a = [56.0, 58.0, 60.0, 62.0, 64.0];
        let b = [68.0, 70.0, 72.0, 74.0, 76.0];
        let r = welch_t_test(&a, &b, WELCH_CONFIDENCE).unwrap();
        // scipy.stats.ttest_ind(a, b, equal_var=False): t=-6.0, p≈3.234e-4,
        // df=8.0, 95% CI for (mean(b) - mean(a)) ≈ [7.388, 16.612].
        assert!(near_scipy(r.p_value, 3.234e-4));
        assert!(r.p_value < 0.05, "p-value should be significant: {r:?}");
        assert!(near_scipy(r.ci_low, 7.387_992));
        assert!(near_scipy(r.ci_high, 16.612_008));
    }

    #[test]
    fn welch_known_not_significant_case() {
        // Same shape as the significant case but the arms barely differ.
        let a = [56.0, 58.0, 60.0, 62.0, 64.0];
        let b = [57.0, 59.0, 61.0, 63.0, 65.0];
        let r = welch_t_test(&a, &b, WELCH_CONFIDENCE).unwrap();
        // scipy: t=-0.5, p≈0.6305, df=8.0, 95% CI ≈ [-3.612, 5.612].
        assert!(near_scipy(r.p_value, 0.630_536));
        assert!(r.p_value > 0.05, "p-value should not be significant: {r:?}");
        assert!(near_scipy(r.ci_low, -3.612_008));
        assert!(near_scipy(r.ci_high, 5.612_008));
    }

    #[test]
    fn welch_handles_unequal_variance_where_pooled_would_disagree() {
        // The whole point of Welch's over a naive pooled-variance (Student's)
        // t-test: a tiny, high-variance sample vs a much larger, low-variance
        // one. A pooled test shares one variance estimate across both arms,
        // weighted toward the bigger (here, falsely tight) sample, so it
        // under-estimates the uncertainty in the small arm's mean and calls
        // this pair significant; Welch's own per-arm variance in the
        // standard error doesn't make that mistake and correctly says the
        // tiny sample's mean is too uncertain to call.
        let a = [15.0, 105.0, 60.0]; // n=3, mean 60, huge spread (var 2025).
        let b = [
            87.6,
            87.688_888_9,
            87.777_777_8,
            87.866_666_7,
            87.955_555_6,
            88.044_444_4,
            88.133_333_3,
            88.222_222_2,
            88.311_111_1,
            88.4,
        ]; // n=10, mean ≈88, tiny spread.

        let welch = welch_t_test(&a, &b, WELCH_CONFIDENCE).unwrap();
        // scipy.stats.ttest_ind(a, b, equal_var=False): p≈0.3939, df≈2.0.
        assert!(near_scipy(welch.p_value, 0.393_877));
        assert!(
            welch.p_value > 0.05,
            "Welch's should NOT call this significant: {welch:?}"
        );

        // A naive pooled-variance t-test on the same data, computed directly
        // here (not production code — this is the point of comparison):
        // pools the two sample variances by degrees of freedom instead of
        // keeping them separate in the standard error.
        let na = a.len() as f64;
        let nb = b.len() as f64;
        let mean_a = a.iter().sum::<f64>() / na;
        let mean_b = b.iter().sum::<f64>() / nb;
        let var_a = a.iter().map(|v| (v - mean_a).powi(2)).sum::<f64>() / (na - 1.0);
        let var_b = b.iter().map(|v| (v - mean_b).powi(2)).sum::<f64>() / (nb - 1.0);
        let pooled_df = na + nb - 2.0;
        let pooled_var = ((na - 1.0) * var_a + (nb - 1.0) * var_b) / pooled_df;
        let pooled_se = (pooled_var * (1.0 / na + 1.0 / nb)).sqrt();
        let pooled_t = (mean_b - mean_a) / pooled_se;
        let pooled_p = super::t_two_tailed_p(pooled_t, pooled_df);
        // scipy.stats.ttest_ind(a, b, equal_var=True): p≈0.04866 — the
        // disagreement this test exists to demonstrate: the same data calls
        // significant under a pooled test and not significant under Welch's.
        assert!(near_scipy(pooled_p, 0.048_657));
        assert!(
            pooled_p < 0.05,
            "the naive pooled test should (wrongly) call this significant: {pooled_p}"
        );
    }

    #[test]
    fn welch_handles_unequal_sample_size_per_arm() {
        // n=7 vs n=3 — the arms were never going to collect the same number
        // of runs; Welch's doesn't require it.
        let a = [50.0, 52.0, 54.0, 51.0, 53.0, 55.0, 49.0];
        let b = [58.0, 60.0, 56.0];
        let r = welch_t_test(&a, &b, WELCH_CONFIDENCE).unwrap();
        // scipy: t≈-4.2426, p≈0.01221, df≈4.1538, 95% CI ≈ [2.130, 9.870].
        assert!(near_scipy(r.p_value, 0.012_209));
        assert!(r.p_value < 0.05, "p-value should be significant: {r:?}");
        assert!(near_scipy(r.ci_low, 2.130_207));
        assert!(near_scipy(r.ci_high, 9.869_793));
    }

    #[test]
    fn welch_needs_at_least_two_values_per_arm() {
        assert!(welch_t_test(&[1.0], &[1.0, 2.0], WELCH_CONFIDENCE).is_none());
        assert!(welch_t_test(&[1.0, 2.0], &[1.0], WELCH_CONFIDENCE).is_none());
    }

    #[test]
    fn verdict_populates_welch_fields_once_a_call_lands() {
        // Integration check: compute_verdict wires welch_t_test's output onto
        // the ArmDelta it returns, gated the same way the noise-band call is
        // (only once both arms are at `need` runs).
        let test = session(AbAxis::Build);
        let runs = vec![
            tagged_run(&test, "a", 56.0, 54.0, 58.0),
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 64.0, 62.0, 66.0),
            tagged_run(&test, "b", 68.0, 66.0, 70.0),
            tagged_run(&test, "b", 72.0, 70.0, 74.0),
            tagged_run(&test, "b", 76.0, 74.0, 78.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::LikelyReal);
        assert!(delta_b.p_value.is_some());
        assert!(delta_b.p_value.unwrap() < 0.05);
        assert!(delta_b.avg_fps_ci_low.is_some());
        assert!(delta_b.avg_fps_ci_high.is_some());
        assert!(delta_b.avg_fps_ci_low.unwrap() < delta_b.avg_fps_ci_high.unwrap());

        // Still gated below the 3-run floor: no call, so no Welch fields.
        let runs2 = vec![
            tagged_run(&test, "a", 56.0, 54.0, 58.0),
            tagged_run(&test, "a", 64.0, 62.0, 66.0),
            tagged_run(&test, "b", 68.0, 66.0, 70.0),
            tagged_run(&test, "b", 76.0, 74.0, 78.0),
        ];
        let verdict2 = compute_verdict(&test, &runs2);
        let delta_b2 = verdict2.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b2.call, super::VerdictCall::InsufficientData);
        assert!(delta_b2.p_value.is_none());
        assert!(delta_b2.avg_fps_ci_low.is_none());
        assert!(delta_b2.avg_fps_ci_high.is_none());

        // The control arm never carries Welch fields — there's nothing to
        // test it against.
        let delta_a = verdict.deltas.iter().find(|d| d.arm_id == "a").unwrap();
        assert!(delta_a.p_value.is_none());
    }

    #[test]
    fn settings_diff_ignores_the_target_setting() {
        let a: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::from([
            ("x".to_string(), "1".to_string()),
            ("y".to_string(), "2".to_string()),
        ]);
        let b: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::from([
            ("x".to_string(), "9".to_string()),
            ("y".to_string(), "2".to_string()),
        ]);
        assert!(settings_diff(&a, &b, Some("x")).is_empty());
        assert_eq!(settings_diff(&a, &b, None), vec!["x".to_string()]);
    }

    #[test]
    fn verdict_calls_likely_real_beyond_noise_band() {
        let test = session(AbAxis::Build);
        // a: [56, 60, 64] → median 60, std dev 4; b: [68, 72, 76] → median 72,
        // std dev 4. Band = sqrt(4² + 4²) ≈ 5.66; the +12 delta exceeds it.
        let runs = vec![
            tagged_run(&test, "a", 56.0, 54.0, 58.0),
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 64.0, 62.0, 66.0),
            tagged_run(&test, "b", 68.0, 66.0, 70.0),
            tagged_run(&test, "b", 72.0, 70.0, 74.0),
            tagged_run(&test, "b", 76.0, 74.0, 78.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::LikelyReal);
        assert!((delta_b.avg_fps_delta - 12.0).abs() < 0.01);
        assert!(delta_b.summary.contains("likely real"));
        assert!(delta_b.summary.contains("noise band"));
        assert!(verdict.summary.contains("beyond run-to-run noise"));
        // Control delta is the baseline.
        let delta_a = verdict.deltas.iter().find(|d| d.arm_id == "a").unwrap();
        assert_eq!(delta_a.call, super::VerdictCall::Control);
    }

    #[test]
    fn verdict_calls_within_noise_band() {
        let test = session(AbAxis::Build);
        // a: [40, 50, 60] → median 50, std dev 10; b: [50, 60, 70] → median 60,
        // std dev 10. Band = sqrt(10² + 10²) ≈ 14.14; the +10 delta is inside.
        let runs = vec![
            tagged_run(&test, "a", 40.0, 38.0, 42.0),
            tagged_run(&test, "a", 50.0, 48.0, 52.0),
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "b", 50.0, 48.0, 52.0),
            tagged_run(&test, "b", 60.0, 58.0, 62.0),
            tagged_run(&test, "b", 70.0, 68.0, 72.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::WithinNoise);
        assert!(delta_b.summary.contains("within noise"));
    }

    #[test]
    fn verdict_gates_calls_until_enough_runs() {
        let test = session(AbAxis::Build);
        // Two runs per arm with a delta that would exceed the noise band
        // (median delta +12, band ≈ 8) — still no call until the 3-run
        // minimum is met. This is the regression guard for calling a
        // difference LikelyReal on one or two samples.
        let runs = vec![
            tagged_run(&test, "a", 56.0, 54.0, 58.0),
            tagged_run(&test, "a", 64.0, 62.0, 66.0),
            tagged_run(&test, "b", 68.0, 66.0, 70.0),
            tagged_run(&test, "b", 76.0, 74.0, 78.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::InsufficientData);
        assert!(delta_b.summary.contains("2 of 3"));
        assert!(delta_b.summary.contains("keep collecting"));

        // The session's own repetitions gate too: 4 required, 3 collected.
        let mut test4 = session(AbAxis::Build);
        test4.repetitions = 4;
        let runs3 = vec![
            tagged_run(&test4, "a", 56.0, 54.0, 58.0),
            tagged_run(&test4, "a", 60.0, 58.0, 62.0),
            tagged_run(&test4, "a", 64.0, 62.0, 66.0),
            tagged_run(&test4, "b", 68.0, 66.0, 70.0),
            tagged_run(&test4, "b", 72.0, 70.0, 74.0),
            tagged_run(&test4, "b", 76.0, 74.0, 78.0),
        ];
        let verdict4 = compute_verdict(&test4, &runs3);
        let delta_b4 = verdict4.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b4.call, super::VerdictCall::InsufficientData);
        assert!(delta_b4.summary.contains("3 of 4"));
    }

    #[test]
    fn verdict_marks_missing_arms_insufficient() {
        let test = session(AbAxis::Build);
        // Only the control has runs.
        let runs = vec![tagged_run(&test, "a", 60.0, 58.0, 62.0)];
        let verdict = compute_verdict(&test, &runs);
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::InsufficientData);
        assert!(delta_b.summary.contains("No runs"));
        // No runs at all → every call insufficient, fairness vacuously ok.
        let empty = compute_verdict(&test, &[]);
        assert!(empty.fairness.iter().all(|f| f.ok));
        assert!(empty.summary.contains("No runs"));
    }

    /// A session with no arms at all (a malformed/corrupted session, or one
    /// caught between creation and its first arm being added) must not panic
    /// — the per-arm aggregation and delta loops both run over an empty
    /// `Vec`, so the verdict just comes back with no arms and no deltas.
    #[test]
    fn verdict_with_zero_arms_is_empty_not_a_panic() {
        let mut test = session(AbAxis::Build);
        test.arms = vec![];
        test.control_arm_id = "a".to_string();
        let verdict = compute_verdict(&test, &[]);
        assert!(verdict.arms.is_empty());
        assert!(verdict.deltas.is_empty());
        assert!(verdict.summary.contains("No runs"));
    }

    /// A single-arm session (just the control, no comparison arm added yet)
    /// must report that one arm as the control and produce no deltas beyond
    /// it — not panic looking for a second arm.
    #[test]
    fn verdict_with_one_arm_reports_only_the_control() {
        let mut test = session(AbAxis::Build);
        test.arms = vec![AbArm {
            arm_id: "a".to_string(),
            label: "Build A".to_string(),
            value: None,
        }];
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 62.0, 60.0, 64.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        assert_eq!(verdict.arms.len(), 1);
        assert_eq!(verdict.deltas.len(), 1);
        assert_eq!(verdict.deltas[0].call, super::VerdictCall::Control);
    }

    /// Two arms sharing the SAME human-readable label (a user typo, or two
    /// variants both left at the default name) must stay distinct by
    /// `arm_id` — the verdict must not merge or drop either arm's runs just
    /// because their labels collide.
    #[test]
    fn verdict_keeps_arms_with_duplicate_labels_distinct() {
        let mut test = session(AbAxis::Build);
        test.arms = vec![
            AbArm {
                arm_id: "a".to_string(),
                label: "Variant".to_string(),
                value: None,
            },
            AbArm {
                arm_id: "b".to_string(),
                label: "Variant".to_string(),
                value: None,
            },
        ];
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 62.0, 60.0, 64.0),
            tagged_run(&test, "a", 61.0, 59.0, 63.0),
            tagged_run(&test, "b", 90.0, 88.0, 92.0),
            tagged_run(&test, "b", 92.0, 90.0, 94.0),
            tagged_run(&test, "b", 91.0, 89.0, 93.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        assert_eq!(verdict.arms.len(), 2);
        let arm_a = verdict.arms.iter().find(|a| a.arm_id == "a").unwrap();
        let arm_b = verdict.arms.iter().find(|a| a.arm_id == "b").unwrap();
        assert_eq!(arm_a.label, "Variant");
        assert_eq!(arm_b.label, "Variant");
        // Each arm's own runs, not merged together.
        assert_eq!(arm_a.run_count, 3);
        assert_eq!(arm_b.run_count, 3);
        assert!(near_scipy(arm_a.avg_fps_median, 61.0));
        assert!(near_scipy(arm_b.avg_fps_median, 91.0));
        let delta_b = verdict.deltas.iter().find(|d| d.arm_id == "b").unwrap();
        assert_eq!(delta_b.call, super::VerdictCall::LikelyReal);
    }

    /// `control_arm_id` naming an id that isn't in `arms` at all (a stray
    /// value from a corrupted session file, or an arm that was removed) must
    /// not panic — no arm is ever marked `is_control`, so every arm's delta
    /// falls through to the "no control arm" branch.
    #[test]
    fn verdict_with_a_control_arm_id_matching_no_arm_reports_no_control() {
        let mut test = session(AbAxis::Build);
        test.control_arm_id = "does-not-exist".to_string();
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "b", 70.0, 68.0, 72.0),
        ];
        let verdict = compute_verdict(&test, &runs);
        assert!(verdict.arms.iter().all(|a| !a.is_control));
        for delta in &verdict.deltas {
            assert!(!delta.is_control);
            assert_eq!(delta.call, super::VerdictCall::InsufficientData);
            assert!(delta.summary.contains("No control arm"));
        }
    }

    #[test]
    fn fairness_flags_scene_mismatch_and_excludes_the_run() {
        let test = session(AbAxis::Build);
        let mut stray = tagged_run(&test, "b", 70.0, 68.0, 72.0);
        stray.scene_macro_hash = "different-hash".to_string();
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 61.0, 59.0, 63.0),
            stray,
        ];
        let verdict = compute_verdict(&test, &runs);
        let scene = verdict
            .fairness
            .iter()
            .find(|f| f.label == "Scene")
            .unwrap();
        assert!(!scene.ok);
        assert!(scene.detail.contains("excluded"));
        // The stray run is excluded from arm B's aggregation.
        let arm_b = verdict.arms.iter().find(|a| a.arm_id == "b").unwrap();
        assert_eq!(arm_b.run_count, 0);
    }

    #[test]
    fn fairness_flags_contaminated_runs_and_excludes_them() {
        let test = session(AbAxis::Build);
        // Arm B's second run was measured while background load competed for
        // resources — excluded from the aggregation, flagged in the fairness
        // checklist's Background item.
        let mut dirty = tagged_run(&test, "b", 70.0, 68.0, 72.0);
        dirty.contaminated = true;
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 61.0, 59.0, 63.0),
            tagged_run(&test, "b", 68.0, 66.0, 70.0),
            dirty,
        ];
        let verdict = compute_verdict(&test, &runs);
        let background = verdict
            .fairness
            .iter()
            .find(|f| f.label == "Background")
            .unwrap();
        assert!(!background.ok);
        assert!(background.detail.contains("contaminated"));
        assert!(background.detail.contains("excluded"));
        // The contaminated run is excluded from arm B's aggregation; the
        // clean one still counts.
        let arm_b = verdict.arms.iter().find(|a| a.arm_id == "b").unwrap();
        assert_eq!(arm_b.run_count, 1);
        // A fully clean session keeps the Background item ok.
        let clean = compute_verdict(
            &test,
            &[
                tagged_run(&test, "a", 60.0, 58.0, 62.0),
                tagged_run(&test, "a", 61.0, 59.0, 63.0),
            ],
        );
        let clean_bg = clean
            .fairness
            .iter()
            .find(|f| f.label == "Background")
            .unwrap();
        assert!(clean_bg.ok);
        assert!(clean_bg.detail.contains("clean background load"));
    }

    #[test]
    fn fingerprint_strictness_excludes_same_input_different_start_state() {
        // The whole point of the fingerprint: two runs with identical input
        // (same name, same content hash, same checkpoint) but a different
        // start state are NOT the same scene once both sides carry a
        // fingerprint.
        let mut test = session(AbAxis::Build);
        test.scene_fingerprint = "fp-pinned".to_string();
        let mut same_state = tagged_run(&test, "b", 70.0, 68.0, 72.0);
        same_state.scene_fingerprint = "fp-pinned".to_string();
        let mut other_state = tagged_run(&test, "b", 75.0, 73.0, 77.0);
        other_state.scene_fingerprint = "fp-different-start-state".to_string();
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 61.0, 59.0, 63.0),
            same_state,
            other_state,
        ];
        let verdict = compute_verdict(&test, &runs);
        let scene = verdict
            .fairness
            .iter()
            .find(|f| f.label == "Scene")
            .unwrap();
        assert!(!scene.ok);
        assert!(scene.detail.contains("excluded"));
        // Only the same-state run counts toward arm B; the different-start-
        // state run is excluded despite the matching name/hash/checkpoint.
        let arm_b = verdict.arms.iter().find(|a| a.arm_id == "b").unwrap();
        assert_eq!(arm_b.run_count, 1);
    }

    #[test]
    fn settings_axis_ignores_the_target_setting_but_flags_other_drift() {
        let mut test = session(AbAxis::Settings);
        test.target_setting = Some("shadow_quality".to_string());
        // Arm B ran with the target setting changed — that's the experiment.
        let mut b_run = tagged_run(&test, "b", 70.0, 68.0, 72.0);
        b_run
            .settings_snapshot
            .insert("shadow_quality".to_string(), "ultra".to_string());
        let runs = vec![
            tagged_run(&test, "a", 60.0, 58.0, 62.0),
            tagged_run(&test, "a", 61.0, 59.0, 63.0),
            b_run,
        ];
        let verdict = compute_verdict(&test, &runs);
        let settings = verdict
            .fairness
            .iter()
            .find(|f| f.label == "Settings")
            .unwrap();
        assert!(
            settings.ok,
            "target-setting change must be allowed: {}",
            settings.detail
        );
        assert_eq!(
            verdict
                .arms
                .iter()
                .find(|a| a.arm_id == "b")
                .unwrap()
                .run_count,
            1
        );

        // A run that also drifted a NON-target setting is excluded and flagged.
        let mut bad = tagged_run(&test, "b", 75.0, 73.0, 77.0);
        bad.settings_snapshot
            .insert("resolution".to_string(), "2560x1440".to_string());
        let runs2 = vec![tagged_run(&test, "a", 60.0, 58.0, 62.0), bad];
        let verdict2 = compute_verdict(&test, &runs2);
        let settings2 = verdict2
            .fairness
            .iter()
            .find(|f| f.label == "Settings")
            .unwrap();
        assert!(!settings2.ok);
        assert_eq!(
            verdict2
                .arms
                .iter()
                .find(|a| a.arm_id == "b")
                .unwrap()
                .run_count,
            0
        );
    }

    #[test]
    fn store_round_trips_save_list_load_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = AbTestStore::new(dir.path().to_path_buf());
        let test = session(AbAxis::Custom);
        store.save(&test).unwrap();
        assert_eq!(store.list().len(), 1);
        let loaded = store.load(&test.id).unwrap();
        assert_eq!(loaded.id, test.id);
        assert_eq!(loaded.axis, AbAxis::Custom);
        assert_eq!(loaded.arms.len(), 2);
        store.delete(&test.id).unwrap();
        assert!(store.list().is_empty());
        assert!(store.load(&test.id).is_none());
    }

    /// `load_result` must tell "no session" (`Ok(None)`) apart from "the
    /// session exists but its `ab.json` is unreadable" (`Err`). Before it,
    /// both looked like `load`'s `None` and callers reported a corrupt
    /// session as if it had been deleted.
    #[test]
    fn load_result_tells_a_missing_session_apart_from_a_corrupt_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = AbTestStore::new(dir.path().to_path_buf());

        // Missing: nothing was ever saved under this id.
        assert!(
            store
                .load_result("2026-12-19_120000_nope")
                .unwrap()
                .is_none()
        );

        // Corrupt: a saved session whose `ab.json` is truncated.
        let test = session(AbAxis::Custom);
        store.save(&test).unwrap();
        std::fs::write(
            dir.path().join(&test.id).join("ab.json"),
            r#"{"id":"2026-12-17_12"#,
        )
        .unwrap();
        let err = store.load_result(&test.id).unwrap_err();
        assert!(
            err.contains("corrupt"),
            "expected a corruption report, got: {err}"
        );

        // The old `load` still collapses both into None — callers that only
        // need the session use it; callers that report use `load_result`.
        assert!(store.load(&test.id).is_none());
    }

    /// A corrupt `ab.json` must not just silently shrink the list: `list`
    /// drops it like before (for callers that don't care), but
    /// `list_with_failures` reports it instead of losing the signal that a
    /// session is missing from the picture. This is the regression guard
    /// for the C2 fix — before it, `AbTestStore` had no way to tell "no
    /// sessions" apart from "one session's file is corrupt".
    #[test]
    fn list_with_failures_reports_unparseable_sessions_separately() {
        let dir = tempfile::tempdir().unwrap();
        let store = AbTestStore::new(dir.path().to_path_buf());
        let test = session(AbAxis::Custom);
        store.save(&test).unwrap();

        // A second, corrupt session folder: a truncated `ab.json`, as a
        // crash mid-write (before `save` used an atomic tmp+rename) would
        // leave behind.
        let corrupt_dir = dir.path().join("2026-12-17_130000_corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        std::fs::write(
            corrupt_dir.join("ab.json"),
            r#"{"id":"2026-12-17_130000_cor"#,
        )
        .unwrap();

        // `list` keeps its old shape: just the readable sessions.
        assert_eq!(store.list().len(), 1);

        // `list_with_failures` surfaces the corrupt one as a count instead
        // of letting it vanish with no signal.
        let (tests, failed) = store.list_with_failures();
        assert_eq!(tests.len(), 1);
        assert_eq!(failed, 1, "the truncated ab.json must count as a failure");
    }

    /// `save` must land `ab.json` via temp-then-rename: a blocked temp write
    /// fails without touching the session already on disk, and a successful
    /// save (including an overwrite) leaves no `.tmp` sibling behind. Before
    /// the fix the direct write ignored the blocked `.tmp` path, overwrote the
    /// old session and returned `Ok`.
    #[test]
    fn store_save_is_atomic_and_preserves_the_previous_session_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let store = AbTestStore::new(dir.path().to_path_buf());
        let test = session(AbAxis::Custom);
        store.save(&test).unwrap();

        let ab_json = dir.path().join(&test.id).join("ab.json");
        assert!(ab_json.is_file());
        assert!(
            !dir.path().join(&test.id).join("ab.json.tmp").exists(),
            "successful save must not leave a temp file"
        );

        // Block the sibling temp path with a directory so staging fails.
        let tmp_blocker = dir.path().join(&test.id).join("ab.json.tmp");
        std::fs::create_dir_all(&tmp_blocker).unwrap();

        let mut changed = test.clone();
        changed.repetitions = 7;
        changed.scene_name = "Replaced".to_string();
        assert!(
            store.save(&changed).is_err(),
            "save must fail when its temp file can't be written"
        );
        let after = store.load(&test.id).expect("old session must survive");
        assert_eq!(after.repetitions, 2, "failed save must not touch ab.json");
        assert_eq!(after.scene_name, "Downtown Drive");

        // Remove the blocker: an overwrite still works via rename and leaves
        // no temp sibling.
        std::fs::remove_dir_all(&tmp_blocker).unwrap();
        store.save(&changed).unwrap();
        assert_eq!(store.load(&test.id).unwrap().repetitions, 7);
        assert!(!tmp_blocker.exists(), "rename must consume the temp file");
    }

    #[test]
    fn store_rejects_ids_that_could_escape_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let store = AbTestStore::new(dir.path().to_path_buf());
        for bad in ["", "..", "a..b", "../x", "C:\\Windows", "a\\b"] {
            assert!(store.load(bad).is_none(), "id {bad:?} must not load");
            assert!(store.delete(bad).is_err(), "id {bad:?} must not delete");
        }
    }

    #[test]
    fn make_ab_id_output_is_always_valid() {
        for name in ["Build Compare", "RT off", "!!!", "a"] {
            let id = make_ab_id(name);
            assert!(
                crate::run_record::validate_run_id(&id).is_ok(),
                "id {id:?} should be valid"
            );
        }
    }

    /// Parity guard: the frontend's TypeScript port (`computeVerdict` in
    /// frontend/src/lib/verdict.ts) asserts the exact same shared vectors under
    /// vitest (frontend/src/lib/verdict.test.ts). If this test and the frontend
    /// test ever disagree, one of the two implementations has drifted — that
    /// disagreement is the whole point of the shared fixture.
    #[test]
    fn verdict_matches_shared_frontend_vectors() {
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct ExpectedArm {
            arm_id: String,
            run_count: usize,
            avg_fps_median: f64,
            low_1pct_median: f64,
            frame_ms_p95_median: f64,
            hitch_count_median: f64,
        }

        #[derive(Deserialize)]
        struct ExpectedDelta {
            arm_id: String,
            call: String,
            avg_fps_delta: f64,
            avg_fps_delta_pct: f64,
            low_1pct_delta: f64,
            frame_ms_p95_delta: f64,
        }

        #[derive(Deserialize)]
        struct Expected {
            arms: Vec<ExpectedArm>,
            deltas: Vec<ExpectedDelta>,
            /// Checklist order: [Scene, Settings, Hardware, Driver, Background]
            /// (Settings is absent on a Custom axis — the vectors are all
            /// Build/Settings axis, so every case pins five).
            fairness_ok: Vec<bool>,
        }

        #[derive(Deserialize)]
        struct Case {
            name: String,
            input: CaseInput,
            expected: Expected,
        }

        #[derive(Deserialize)]
        struct CaseInput {
            test: AbTest,
            runs: Vec<crate::run_record::RunRecord>,
        }

        #[derive(Deserialize)]
        struct Vectors {
            cases: Vec<Case>,
        }

        fn call_name(call: &super::VerdictCall) -> &'static str {
            match call {
                super::VerdictCall::Control => "Control",
                super::VerdictCall::LikelyReal => "LikelyReal",
                super::VerdictCall::WithinNoise => "WithinNoise",
                super::VerdictCall::InsufficientData => "InsufficientData",
            }
        }

        /// Small tolerance: both implementations do identical double arithmetic,
        /// but the fixture round-trips through decimal literals.
        fn near(a: f64, b: f64) -> bool {
            (a - b).abs() < 1e-6
        }

        let raw = include_str!("../../frontend/src/test-vectors/verdict-vectors.json");
        let vectors: Vectors =
            serde_json::from_str(raw).expect("shared verdict vectors must parse");
        assert!(
            !vectors.cases.is_empty(),
            "the shared vector file must not be empty"
        );

        for case in &vectors.cases {
            let verdict = compute_verdict(&case.input.test, &case.input.runs);

            assert_eq!(
                verdict.arms.len(),
                case.expected.arms.len(),
                "case {}: arm count",
                case.name
            );
            for (arm, exp) in verdict.arms.iter().zip(&case.expected.arms) {
                assert_eq!(arm.arm_id, exp.arm_id, "case {}: arm order", case.name);
                assert_eq!(
                    arm.run_count, exp.run_count,
                    "case {}: arm {} run_count",
                    case.name, exp.arm_id
                );
                assert!(
                    near(arm.avg_fps_median, exp.avg_fps_median),
                    "case {}: arm {} avg_fps_median: {} != {}",
                    case.name,
                    exp.arm_id,
                    arm.avg_fps_median,
                    exp.avg_fps_median
                );
                assert!(
                    near(arm.low_1pct_median, exp.low_1pct_median),
                    "case {}: arm {} low_1pct_median: {} != {}",
                    case.name,
                    exp.arm_id,
                    arm.low_1pct_median,
                    exp.low_1pct_median
                );
                assert!(
                    near(arm.frame_ms_p95_median, exp.frame_ms_p95_median),
                    "case {}: arm {} frame_ms_p95_median: {} != {}",
                    case.name,
                    exp.arm_id,
                    arm.frame_ms_p95_median,
                    exp.frame_ms_p95_median
                );
                assert!(
                    near(arm.hitch_count_median, exp.hitch_count_median),
                    "case {}: arm {} hitch_count_median: {} != {}",
                    case.name,
                    exp.arm_id,
                    arm.hitch_count_median,
                    exp.hitch_count_median
                );
            }

            assert_eq!(
                verdict.deltas.len(),
                case.expected.deltas.len(),
                "case {}: delta count",
                case.name
            );
            for (delta, exp) in verdict.deltas.iter().zip(&case.expected.deltas) {
                assert_eq!(delta.arm_id, exp.arm_id, "case {}: delta order", case.name);
                assert_eq!(
                    call_name(&delta.call),
                    exp.call,
                    "case {}: arm {} call",
                    case.name,
                    exp.arm_id
                );
                assert!(
                    near(delta.avg_fps_delta, exp.avg_fps_delta),
                    "case {}: arm {} avg_fps_delta: {} != {}",
                    case.name,
                    exp.arm_id,
                    delta.avg_fps_delta,
                    exp.avg_fps_delta
                );
                assert!(
                    near(delta.avg_fps_delta_pct, exp.avg_fps_delta_pct),
                    "case {}: arm {} avg_fps_delta_pct: {} != {}",
                    case.name,
                    exp.arm_id,
                    delta.avg_fps_delta_pct,
                    exp.avg_fps_delta_pct
                );
                assert!(
                    near(delta.low_1pct_delta, exp.low_1pct_delta),
                    "case {}: arm {} low_1pct_delta: {} != {}",
                    case.name,
                    exp.arm_id,
                    delta.low_1pct_delta,
                    exp.low_1pct_delta
                );
                assert!(
                    near(delta.frame_ms_p95_delta, exp.frame_ms_p95_delta),
                    "case {}: arm {} frame_ms_p95_delta: {} != {}",
                    case.name,
                    exp.arm_id,
                    delta.frame_ms_p95_delta,
                    exp.frame_ms_p95_delta
                );
            }

            assert_eq!(
                verdict.fairness.len(),
                case.expected.fairness_ok.len(),
                "case {}: fairness item count",
                case.name
            );
            for (item, ok) in verdict.fairness.iter().zip(&case.expected.fairness_ok) {
                assert_eq!(
                    item.ok, *ok,
                    "case {}: fairness '{}' ok",
                    case.name, item.label
                );
            }
        }
    }

    /// The A/B id must follow the same slug rule as the run id: for every
    /// scene in the shared demo vectors, the id is the current stamp plus the
    /// vector's slug (stamp-only when the slug collapses to empty), and always
    /// passes the shared validation chokepoint. The frontend's `makeAbId`
    /// mirror is pinned against the same file under vitest
    /// (frontend/src/test-vectors/demo-parity.test.ts).
    #[test]
    fn make_ab_id_matches_shared_slug_vectors() {
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct Case {
            name: String,
            input: String,
            expected: String,
        }

        #[derive(Deserialize)]
        struct SlugSection {
            cases: Vec<Case>,
        }

        #[derive(Deserialize)]
        struct Vectors {
            slug: SlugSection,
        }

        let raw = include_str!("../../frontend/src/test-vectors/demo-vectors.json");
        let vectors: Vectors = serde_json::from_str(raw).expect("shared demo vectors must parse");
        assert!(
            !vectors.slug.cases.is_empty(),
            "the shared vector file must not be empty"
        );

        for case in &vectors.slug.cases {
            let id = make_ab_id(&case.input);
            assert!(
                crate::run_record::validate_run_id(&id).is_ok(),
                "case {}: A/B id {id:?} should be valid",
                case.name
            );
            if case.expected.is_empty() {
                // Stamp-only id: exactly the `%Y-%m-%d_%H%M%S` shape (17 chars),
                // no suffix.
                assert_eq!(id.len(), 17, "case {}: stamp-only id length", case.name);
            } else {
                assert!(
                    id.ends_with(&format!("_{}", case.expected)),
                    "case {}: A/B id {id:?} should end with _{}",
                    case.name,
                    case.expected
                );
            }
        }
    }
}
