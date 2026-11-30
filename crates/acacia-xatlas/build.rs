use std::{env, error::Error, path::Path, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = env::var("CARGO_MANIFEST_DIR")?;
    let root = Path::new(&manifest)
        .parent()
        .and_then(Path::parent)
        .ok_or("acacia-xatlas must be built from the Acacia workspace")?;
    println!("cargo:rerun-if-changed={}", root.join(".config/vendor").display());
    println!("cargo:rerun-if-changed={}", root.join("vendor/xatlas").display());
    println!("cargo:rerun-if-changed=native");
    let status = Command::new("cmake")
        .args(["-DACACIA_VENDOR_CHECK_ONLY=ON", "-DACACIA_VENDOR_SOURCES=xatlas", "-P"])
        .arg(root.join(".config/vendor/sources.cmake"))
        .status()
        .map_err(|error| {
            format!(
                "native source check needs CMake: {error}; run `just vendor sources -DACACIA_VENDOR_SOURCES=xatlas`"
            )
        })?;
    if !status.success() {
        return Err("xatlas source is missing or stale; run `just vendor sources -DACACIA_VENDOR_SOURCES=xatlas` at the workspace root".into());
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("native/bridge.cpp")
        .file("native/upstream.cpp")
        .include(root.join("vendor/xatlas/source/xatlas"))
        .define("XA_MULTITHREADED", "0")
        .define("XA_PROFILE", "0")
        .define("XA_DEBUG", "0")
        .define("NDEBUG", None)
        // Keep the same IEEE operations and software math on every target.
        .flag("-fno-fast-math")
        .flag("-ffp-contract=off")
        .flag("-fno-builtin")
        .warnings(false)
        .compile("acacia_xatlas");
    Ok(())
}
