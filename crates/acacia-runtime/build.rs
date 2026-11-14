// Ensure the runtime binary exports its `acacia_*` extern "C" symbols, and only
// those, in the dynamic symbol table on Linux. The managed runtime resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. By default Linux
// binaries do not export their symbols; managed P/Invoke then fails with
// `EntryPointNotFoundException: Unable to find an entry point named
// 'acacia_*' in shared library 'acacia_ffi'`.
//
// Windows uses the GNU target so the PE linker can export the complete FFI
// surface, including arbitrary statically linked plugin symbols, without a
// generated MSVC .def inventory.
//
// Keyed on `CARGO_CFG_TARGET_OS` (the build *target*), not `cfg!(target_os)`:
// build scripts are compiled for the host, so a `cfg!` check would emit this
// GNU-ld flag for every cross compile from a Linux host -- rust-lld's wasm and
// MSVC flavors reject it and the bin link fails.
fn main() {
    configure_shader_library();
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => {
            println!(
                "cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic-symbol=acacia_*"
            );
            println!("cargo:rustc-link-arg=-Wl,--export-dynamic-symbol=acacia_*");
        }
        Ok("windows") => {
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols");
            // GNU ld for PE has no root for a `linkme` element's section, so
            // `--gc-sections` empties every registration slice: linked plugins and
            // `#[script]` and `#[data]` records. Tests collect them too.
            if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
                println!("cargo:rustc-link-arg=-Wl,--no-gc-sections");
            }
        }
        _ => {}
    }

    link_android_cxx_runtime();
}

fn configure_shader_library() {
    // The canonical empty container, kept byte for byte in step with
    // `acacia_shader::EMPTY_SHADER_LIBRARY` -- a codec test there pins it --
    // and copied by hand so a bare build needs no shader stack to bake a
    // fallback: `ACSL`, version 1 as a little-endian u32, stored, a body length
    // of 8, a zero blob count and a zero variant count.
    const EMPTY_LIBRARY: &[u8; 25] =
        b"ACSL\x01\x00\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    const VARIABLE: &str = "ACACIA_SHADER_LIBRARY_PATH";

    println!("cargo:rerun-if-env-changed={VARIABLE}");
    let path = match std::env::var_os(VARIABLE) {
        Some(path) => {
            let path = std::path::PathBuf::from(path);
            println!("cargo:rerun-if-changed={}", path.display());
            path
        }
        // The fallback is this script's own output, so it is not watched.
        // Cargo dates a script run from its start, so a file the script
        // writes looks changed to the next build, which would rerun the
        // script and rebuild every crate above this one.
        None => {
            let path = std::path::PathBuf::from(
                std::env::var_os("OUT_DIR").expect("Cargo always provides OUT_DIR"),
            )
            .join("empty-shaders.acsl");
            if std::fs::read(&path).ok().as_deref() != Some(EMPTY_LIBRARY) {
                std::fs::write(&path, EMPTY_LIBRARY).expect("write empty baked shader library");
            }
            path
        }
    };
    if !path.is_file() {
        panic!("baked shader library does not exist: {}", path.display());
    }
    println!("cargo:rustc-env={VARIABLE}={}", path.display());
}

// The Android NDK's `libc++_static.a` -- pulled into the link by C++
// dependencies such as the `oboe` audio backend -- needs `libc++abi` and
// `libunwind` for its exception/RTTI symbols (`__cxa_*`, `operator new`/
// `delete`, `typeinfo for ...`). rustc links with `-nodefaultlibs`, so the NDK
// clang driver does not add the C++ runtime automatically. Emit the three
// libraries as a group *after* the default crate libs so the linker can satisfy
// their circular `libc++_static <-> libc++abi <-> libunwind` references;
// without this the runtime fails to link the moment any reachable code path
// touches `std::string`/exceptions inside the static libc++.
//
// `rustc-link-arg` (unscoped) applies to the parent package's final binary.
// `acacia-runtime-cdylib` repeats this group because dependency build-script
// link arguments do not propagate into the wrapper's final Android link.
//
// Keyed on `CARGO_CFG_TARGET_OS` (the build *target*) rather than
// `cfg!(target_os = "android")`: build scripts are compiled for the host, so a
// `cfg!` check would describe the host (macOS) and never fire on a cross
// compile.
fn link_android_cxx_runtime() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    for arg in [
        "-Wl,--start-group",
        "-lc++_static",
        "-lc++abi",
        "-lunwind",
        "-Wl,--end-group",
    ] {
        println!("cargo:rustc-link-arg={arg}");
    }
}
