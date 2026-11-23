use std::{fs, path::Path};

// Product compilation is covered by the real conformance targets; these
// tests exercise persisted artifacts without invoking a compiler or device.
#[allow(dead_code)]
#[path = "../product_harness/build.rs"]
mod build;
#[allow(dead_code)]
#[path = "../product_harness/prepared.rs"]
mod prepared;
#[cfg(feature = "acacia-rendering")]
use super::product_support as support;

const A_SHA256: &str = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";

fn fixture(root: &Path) {
    for directory in ["products/client", "products/server", "receipts"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }
    fs::write(root.join("products/client/backend-conformance"), b"a").unwrap();
    fs::write(root.join("products/server/backend-conformanceServer"), b"a").unwrap();
    let manifest = serde_json::json!({
        "version": 1,
        "client": "products/client/backend-conformance",
        "server": "products/server/backend-conformanceServer",
        "files": {
            "products/client/backend-conformance": A_SHA256,
            "products/server/backend-conformanceServer": A_SHA256,
        },
    });
    fs::write(
        root.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn prepared_network_products_load_without_the_source_or_build_directory() {
    let directory = tempfile::tempdir().unwrap();
    fixture(directory.path());
    let products = prepared::load(directory.path());
    assert_eq!(fs::read(products.client).unwrap(), b"a");
    assert_eq!(fs::read(products.server).unwrap(), b"a");
}

#[test]
fn changed_network_payload_and_added_runtime_files_require_preparation_again() {
    for added in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        fixture(directory.path());
        let path = directory.path().join(if added {
            "products/client/unrecorded.dll"
        } else {
            "products/client/backend-conformance"
        });
        fs::write(path, b"changed").unwrap();
        assert!(std::panic::catch_unwind(|| prepared::load(directory.path())).is_err());
    }
}

#[test]
fn a_manifest_cannot_select_a_product_outside_its_prepared_directory() {
    let directory = tempfile::tempdir().unwrap();
    fixture(directory.path());
    let path = directory.path().join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["client"] = "../foreign".into();
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(std::panic::catch_unwind(|| prepared::load(directory.path())).is_err());
}
