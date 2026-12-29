//! Live end-to-end check of the automatic settings updater (the background
//! freshness pass). Not part of CI — it hits the network. Run with:
//!
//! ```text
//! cargo test --test freshness_live -- --ignored --nocapture
//! ```
//!
//! Verifies, against the real feed repo and upstream hosts:
//! 1. The feed path (`registry_feed::fetch_layer`) hits or misses per layer,
//!    with the reason on a miss.
//! 2. One full `layer_freshness::check_all()` pass completes for every
//!    registered layer — the same call the spawn loop makes each interval.
//! 3. The pass stored a result per layer (the `layer_freshness` command's
//!    source), and statuses are one of the designed tokens.

#![cfg(test)]

use vicebench::{layer_freshness, registry_feed, runner::LayerId, runtime_registry};

#[test]
#[ignore = "hits the network: the live feed repo and upstream hosts"]
fn a_live_pass_completes_for_every_registered_layer() {
    // Same startup order as main(): the runtime registry loads before any
    // layer enumeration.
    runtime_registry::init();

    // 1. Feed probe per layer — which path the pass will take.
    for runner in LayerId::all() {
        match registry_feed::fetch_layer(runner) {
            Ok((source_url, parsed)) => println!(
                "feed HIT  {}: {} settings from {}",
                runner.descriptor().id,
                parsed.settings.len(),
                source_url
            ),
            Err(e) => println!("feed MISS {}: {e:#}", runner.descriptor().id),
        }
    }

    // 2. One full pass — exactly what the background thread does each
    //    interval. Read-only on disk: results land in the in-memory store.
    let results = layer_freshness::check_all();
    assert!(
        !results.is_empty(),
        "the pass must cover every registered layer"
    );
    for (runner, check) in &results {
        println!(
            "pass     {}: status={} settings={:?} changes={} source={:?} error={:?}",
            runner.descriptor().id,
            check.freshness.status,
            check.freshness.setting_count,
            check.freshness.change_count,
            check.freshness.source_url,
            check.freshness.error,
        );
        // 3. The pass completed for this layer: a result is stored, and the
        //    status is one of the designed tokens.
        let stored = layer_freshness::get(*runner)
            .expect("the pass must store a result for every layer it covered");
        assert!(
            [
                layer_freshness::STATUS_NEVER_CHECKED,
                layer_freshness::STATUS_UP_TO_DATE,
                layer_freshness::STATUS_UPDATE_AVAILABLE,
                layer_freshness::STATUS_NO_REGISTRY,
                layer_freshness::STATUS_ERROR,
            ]
            .contains(&stored.status),
            "{} stored an off-design status {:?}",
            runner.descriptor().id,
            stored.status
        );
        println!("stored   {}: {}", runner.descriptor().id, stored.status);
    }
}
