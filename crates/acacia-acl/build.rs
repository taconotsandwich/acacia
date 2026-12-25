use std::{env, error::Error, path::Path, process::Command};

/// The stamp at the root of an engine source that a bundle ships.
const ENGINE_IDENTITY_FILE: &str = "engine-build.json";

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = env::var("CARGO_MANIFEST_DIR")?;
    let root = Path::new(&manifest)
        .parent()
        .and_then(Path::parent)
        .ok_or("acacia-acl must be built from the Acacia workspace")?;
    println!("cargo:rerun-if-changed={}", root.join(".config/vendor").display());
    println!("cargo:rerun-if-changed={}", root.join("vendor/acl").display());
    println!("cargo:rerun-if-changed={}", root.join("vendor/rtm").display());
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-env-changed=CMAKE");

    // A bundle ships the sources its own build has checked, and a computer
    // that builds a game with it need not have CMake.
    if !root.join(ENGINE_IDENTITY_FILE).is_file() {
        check_sources(root)?;
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .file("native/bridge.cpp")
        .include(root.join("vendor/acl/includes"))
        .include(root.join("vendor/rtm/includes"));
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32")
        && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("unknown")
    {
        build
            .cpp_link_stdlib(None)
            .flag("-ffreestanding")
            .flag("-fno-exceptions")
            .flag("-fno-rtti")
            .flag("-fvisibility=hidden")
            .include("native/wasm-shim");
    }
    if std::env::var_os("CARGO_FEATURE_AUTHORING").is_some() {
        build.define("ACACIA_ACL_AUTHORING", None);
    }
    build.compile("acacia_acl");
    Ok(())
}

/// Checking never downloads or changes native sources, including offline builds.
/// `CMAKE` names the program, as it does for the `cmake` crate, for builds
/// whose PATH does not hold the host's CMake.
fn check_sources(root: &Path) -> Result<(), Box<dyn Error>> {
    let cmake = env::var_os("CMAKE").unwrap_or_else(|| "cmake".into());
    let status = Command::new(cmake)
        .args(["-DACACIA_VENDOR_CHECK_ONLY=ON", "-P"])
        .arg(root.join(".config/vendor/sources.cmake"))
        .status()
        .map_err(|error| format!("native dependency check needs CMake: {error}; run `just vendor`"))?;
    if !status.success() {
        return Err("native sources are missing or outdated; run `just vendor` at the workspace root".into());
    }
    Ok(())
}
