use std::{env, fs, path::Path};

/// The companion plugins this version works with, built by CI from the same
/// commit into `bundled-plugins/` and carried inside the app. A build without
/// them (on a developer's machine) carries empty ones and downloads instead;
/// `VICEBENCH_REQUIRE_PLUGINS` makes that an error, so a release can't.
fn bundle_plugins() {
    println!("cargo:rerun-if-changed=bundled-plugins");
    println!("cargo:rerun-if-env-changed=VICEBENCH_REQUIRE_PLUGINS");
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    for asset in ["ViceBenchNatives.asi", "ViceBenchControl.asi"] {
        let bytes = fs::read(Path::new("bundled-plugins").join(asset)).unwrap_or_default();
        assert!(
            !bytes.is_empty() || env::var_os("VICEBENCH_REQUIRE_PLUGINS").is_none(),
            "bundled-plugins/{asset} is missing"
        );
        fs::write(Path::new(&out).join(asset), bytes).expect("writing to OUT_DIR");
    }
}

fn main() {
    bundle_plugins();
    tauri_build::build()
}
