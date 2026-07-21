// Ensure the runtime binary exports its `acacia_*` extern "C" symbols in the
// dynamic symbol table on Linux. The managed runtime resolves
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
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic");
            println!("cargo:rustc-link-arg=-Wl,--export-dynamic");
        }
        Ok("windows") => {
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols");
        }
        _ => {}
    }

    link_android_cxx_runtime();
    link_static_native_plugins();
}

fn configure_shader_library() {
    const EMPTY_LIBRARY: &[u8; 16] = b"ACSL\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    const VARIABLE: &str = "ACACIA_SHADER_LIBRARY_PATH";

    println!("cargo:rerun-if-env-changed={VARIABLE}");
    let path = match std::env::var_os(VARIABLE) {
        Some(path) => std::path::PathBuf::from(path),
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
    println!("cargo:rerun-if-changed={}", path.display());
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
// `rustc-link-arg` (unscoped) applies to every final link product -- both the
// `libacacia_runtime.so` cdylib loaded by `NativeActivity` and the
// `acacia-runtime` binary -- which `cargo build -p acacia-runtime` builds
// together for the Android target.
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

// RELEASE static linking for native plugins (the design notes). In a release
// build the CLI compiles each native plugin as a `staticlib` and passes the
// produced `.a` archives here via `ACACIA_PLUGIN_STATICLIBS` (paths
// joined with the platform separator). Each archive is linked into the
// `acacia-runtime` host binary and its `extern "C"` symbols are retained and
// exported, so C# `[DllImport("plugin")]` resolves to the host process (the
// `@main` sentinel). DEV builds never set this var and stay dynamic.
//
// We cannot `-force_load`/`--whole-archive` the archive: a Rust `staticlib`
// bundles its own copy of `std`/`alloc` (the `__rust_alloc` / `__rust_dealloc`
// allocator shims, emitted as GLOBAL symbols), so force-loading every member
// collides with the host binary's identical copies and the link fails with
// "duplicate symbol". Instead we hand the archive to the linker as a normal
// input and force-retain only the plugin's `_acacia_manifest` entry symbol
// (every plugin emits it via `acacia_dylib::export_lib!`). That pulls in the
// object holding the plugin's `#[no_mangle]` exports while leaving the
// duplicate std/allocator objects unreferenced -- normal archive resolution
// only pulls members that satisfy still-undefined symbols, and the host's std
// already defines those. Verified on macOS: the plugin's exports land in the
// host binary and the allocator objects are skipped.
fn link_static_native_plugins() {
    println!("cargo:rerun-if-env-changed=ACACIA_PLUGIN_STATICLIBS");

    let Ok(raw) = std::env::var("ACACIA_PLUGIN_STATICLIBS") else {
        return;
    };

    let paths: Vec<std::path::PathBuf> = std::env::split_paths(&raw)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    if paths.is_empty() {
        return;
    }

    // Keyed on the build target, not the host, like `main` above.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // macOS: export the plugin symbols from the host binary so the managed
    // resolver can `dlsym` them through `GetMainProgramHandle()`. Emitted once
    // for the whole set (mirrors the Linux `--export-dynamic` above).
    if target_os == "macos" {
        println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-export_dynamic");
    }

    for path in &paths {
        let path = path.display();

        // Force-retain the plugin's entry symbol so the linker pulls the object
        // carrying its exports even though no host code references it. The
        // archive itself is added as a regular link input. The platform symbol
        // name differs only in the leading underscore the toolchain prepends to
        // the source-level `_acacia_manifest`.
        match target_os.as_str() {
            "macos" => {
                // Mach-O prepends `_` to C symbols, so `_acacia_manifest` becomes
                // `__acacia_manifest` at the linker level.
                println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-u,__acacia_manifest");
                println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
            }
            "linux" => {
                // ELF keeps the source name as-is.
                println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-u,_acacia_manifest");
                println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
            }
            "windows" => {
                // MinGW uses GNU ld syntax even though the output is PE/COFF.
                println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-u,_acacia_manifest");
                println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
            }
            _ => {}
        }
    }
}
