// Ensure the runtime binary exports its `acacia_*` extern "C" symbols, and only
// those, in the dynamic symbol table on Linux. The managed runtime resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. By default Linux
// binaries do not export their symbols; managed P/Invoke then fails with
// `EntryPointNotFoundException: Unable to find an entry point named
// 'acacia_*' in shared library 'acacia_ffi'`.
//
// Windows GNU uses automatic exports of the unmangled names; MSVC entry points
// carry COFF export directives from the shared native_export attribute.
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
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic-symbol=acacia_*");
            println!("cargo:rustc-link-arg=-Wl,--export-dynamic-symbol=acacia_*");
        }
        Ok("windows") if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") => {
            // GNU ld for PE has no root for a `linkme` element's section, so
            // `--gc-sections` empties every registration slice: linked plugins and
            // `#[script]` and `#[data]` records. Tests collect them too.
            // The version script leaves Rust's and C++'s mangled names out, which
            // no import names: they are several times the 65,535 exports a PE
            // image can hold.
            let exports = out_dir().join("exports.ver");
            std::fs::write(&exports, "{ local: _R*; _Z*; };\n").expect("write the export filter");
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols");
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Xlinker");
            println!(
                "cargo:rustc-link-arg-bin=acacia-runtime=--version-script={}",
                exports.display()
            );
            println!("cargo:rustc-link-arg=-Wl,--no-gc-sections");
        }
        _ => {}
    }
}

fn out_dir() -> std::path::PathBuf {
    std::env::var_os("OUT_DIR")
        .expect("Cargo always provides OUT_DIR")
        .into()
}

fn configure_shader_library() {
    // The canonical empty container, kept byte for byte in step with
    // `acacia_shader::EMPTY_SHADER_LIBRARY` -- a codec test there pins it --
    // and copied by hand so a bare build needs no shader stack to bake a
    // fallback: `ACSL`, the current version as a little-endian u32, stored, a body length
    // of 8, a zero blob count and a zero variant count.
    const EMPTY_LIBRARY: &[u8; 25] =
        b"ACSL\x00\x00\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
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
            let path = out_dir().join("empty-shaders.acsl");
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
