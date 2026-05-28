// Ensure the runtime binary exports its `acacia_*` extern "C" symbols in the
// dynamic symbol table on Linux. The managed runtime resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. By default Linux
// binaries do not export their symbols; managed P/Invoke then fails with
// `EntryPointNotFoundException: Unable to find an entry point named
// 'acacia_*' in shared library 'acacia_ffi'`.
//
// macOS and Windows export differently and do not need this flag.
fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic");

    link_static_native_plugins();
}

// RELEASE static linking for native plugins (the design notes). In a release
// build the CLI compiles each native plugin as a `staticlib` and passes the
// produced `.a`/`.lib` archives here via `ACACIA_PLUGIN_STATICLIBS` (paths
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

    // macOS: export the plugin symbols from the host binary so the managed
    // resolver can `dlsym` them through `GetMainProgramHandle()`. Emitted once
    // for the whole set (mirrors the Linux `--export-dynamic` above).
    #[cfg(target_os = "macos")]
    println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-export_dynamic");

    for path in &paths {
        let path = path.display();

        // Force-retain the plugin's entry symbol so the linker pulls the object
        // carrying its exports even though no host code references it. The
        // archive itself is added as a regular link input. The platform symbol
        // name differs only in the leading underscore the toolchain prepends to
        // the source-level `_acacia_manifest`.
        #[cfg(target_os = "macos")]
        {
            // Mach-O prepends `_` to C symbols, so `_acacia_manifest` becomes
            // `__acacia_manifest` at the linker level.
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-u,__acacia_manifest");
            println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
        }

        #[cfg(target_os = "linux")]
        {
            // ELF keeps the source name as-is.
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-u,_acacia_manifest");
            println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
        }

        #[cfg(target_os = "windows")]
        {
            // MSVC: `/INCLUDE` forces symbol retention; the archive is a normal
            // input. x64 C symbols carry no extra decoration.
            println!("cargo:rustc-link-arg-bin=acacia-runtime=/INCLUDE:_acacia_manifest");
            println!("cargo:rustc-link-arg-bin=acacia-runtime={path}");
        }
    }
}
