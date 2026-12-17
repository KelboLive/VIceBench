//! Vendored snapshots of data normally owned by the runner repos (VODKA,
//! LARPCity and larp-more-better). Nothing in this module is ViceBench's
//! own work — see each file's own header for where it came from and how
//! to re-sync it.
// These are verbatim copies of upstream files, so some items are unused
// here but kept for upstream parity. Silencing dead-code for the whole
// vendor tree keeps `cargo check` output reserved for real warnings.
#![allow(dead_code)]
pub mod larp_more_better_settings_registry;
pub mod larp_settings_registry;
pub mod settings_registry;
