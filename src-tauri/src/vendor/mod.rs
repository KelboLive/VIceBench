//! Vendored snapshots of data normally owned by the runner repos (VODKA,
//! LARPCity and larp-more-better). Nothing in this module is ViceBench's
//! own work — see each file's own header for where it came from and how
//! to re-sync it.
// These are verbatim copies of upstream files, so some items are unused
// here but kept for upstream parity. Silencing dead-code for the whole
// vendor tree keeps `cargo check` output reserved for real warnings.
// approx_constant: the upstream data tables embed float constants (e.g.
// PI written with a truncated decimal) that clippy flags as "approximate
// value of PI"; the values must stay byte-identical to upstream, so the
// lint is silenced for the whole vendor tree rather than editing it.
#![allow(dead_code)]
#![allow(clippy::approx_constant)]
// Verbatim upstream copies contain minified data tables (some lines are
// thousands of characters long); rustfmt would churn them, so skip it.
#[rustfmt::skip]
pub mod larp_more_better_settings_registry;
#[rustfmt::skip]
pub mod larp_settings_registry;
#[rustfmt::skip]
pub mod settings_registry;
