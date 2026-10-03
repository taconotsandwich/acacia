extern crate alloc;

#[path = "src/identity.rs"]
mod identity;
use identity::EngineBuildIdentity;
#[path = "src/capture.rs"]
#[allow(dead_code)]
mod capture;

const ENGINE_IDENTITY_FILE: &str = "engine-build.json";
const ENGINE_IDENTITY_ENV: &str = "ACACIA_ENGINE_IDENTITY";

fn main() {
    println!("cargo:rerun-if-env-changed={ENGINE_IDENTITY_ENV}");
    let identity: EngineBuildIdentity = match std::env::var(ENGINE_IDENTITY_ENV) {
        Ok(encoded) => serde_json::from_str(&encoded).expect("invalid supplied engine identity"),
        Err(std::env::VarError::NotPresent) => {
            // Source builds rerun only when HEAD, a ref or the index changes,
            // so the dirty flag refreshes only then: an unstaged edit or a new
            // untracked file shows after the next index write, such as a
            // commit, add or checkout. No wall-clock value enters the stamp.
            let manifest_dir =
                std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
            let root = manifest_dir.parent().unwrap().parent().unwrap();
            for input in capture::rerun_inputs(root).expect("resolve engine identity inputs") {
                println!("cargo:rerun-if-changed={}", input.display());
            }
            capture::from_source(root).expect("resolve engine source identity")
        }
        Err(error) => panic!("invalid {ENGINE_IDENTITY_ENV}: {error}"),
    };
    println!(
        "cargo:rustc-env=ACACIA_ENGINE_VERSION={}",
        identity.version()
    );
    println!("cargo:rustc-env=ACACIA_ENGINE_COMMIT={}", identity.commit());
    println!("cargo:rustc-env=ACACIA_ENGINE_DESCRIPTION={identity}");
    println!(
        "cargo:rustc-env=ACACIA_ENGINE_DIRTY={}",
        identity.is_dirty()
    );
}
