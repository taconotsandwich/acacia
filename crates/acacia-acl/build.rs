use std::{env, error::Error, path::Path, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = env::var("CARGO_MANIFEST_DIR")?;
    let root = Path::new(&manifest)
        .parent()
        .and_then(Path::parent)
        .ok_or("acacia-acl must be built from the Acacia workspace")?;
    let sources = root.join(".config/vendor/sources.cmake");
    println!(
        "cargo:rerun-if-changed={}",
        root.join(".config/vendor").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("vendor/acl").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("vendor/rtm").display()
    );
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-env-changed=CMAKE");

    // Checking never downloads or changes native sources, including offline builds.
    // `CMAKE` names the program, as it does for the `cmake` crate, for builds
    // whose PATH does not hold the host's CMake.
    let cmake = env::var_os("CMAKE").unwrap_or_else(|| "cmake".into());
    let status = Command::new(cmake)
        .args(["-DACACIA_VENDOR_CHECK_ONLY=ON", "-P"])
        .arg(sources)
        .status()
        .map_err(|error| {
            format!("native dependency check needs CMake: {error}; run `just vendor`")
        })?;
    if !status.success() {
        return Err(
            "native sources are missing or outdated; run `just vendor` at the workspace root"
                .into(),
        );
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .file("native/bridge.cpp")
        .include(root.join("vendor/acl/includes"))
        .include(root.join("vendor/rtm/includes"));
    if std::env::var_os("CARGO_FEATURE_AUTHORING").is_some() {
        build.define("ACACIA_ACL_AUTHORING", None);
    }
    build.compile("acacia_acl");
    Ok(())
}
