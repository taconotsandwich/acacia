// Gated end-to-end coverage for the C#-free Rust-script static-link pipeline.
//
// This drives a real desktop `--profile release` build (a nested cargo runtime
// build that statically incorporates the single native plugin), so it is
// `#[ignore]`d and additionally gated on `ACACIA_RUST_STATIC_PROJECT_DIR`.
// `cargo test -p acacia-build` therefore stays fast by default; run it
// explicitly against a scaffolded project:
//
//   ACACIA_RUST_STATIC_PROJECT_DIR=/path/to/project \
//     cargo test -p acacia-build -- --ignored rust_static_scripts
//
// `ACACIA_RUST_STATIC_PROJECT_DIR` must point at a C#-free project: no `.csproj`,
// and `[engine.packages]` that include `acacia-platform-build`, the host platform
// package, and `acacia-script-rs` but NOT `acacia-script-cs`. It must declare
// exactly ONE `[native_plugins]` entry whose crate exposes a `#[script]`, so the
// `release` build takes the single-plugin static path.
//
// On a host client build that path now *inlines* the plugin: it is compiled as
// a path dependency inside a generated `acacia-runtime-host` crate's cargo graph
// (see `inline_host`) rather than force-loaded as a prebuilt staticlib. The
// assertions below are mechanism-agnostic -- they hold for both the inline host
// route and the staticlib route a cross-compile still uses -- and lock the four
// decoupling fixes against regression:
//   - pure-Rust node files pack with no `field_map.bin` (build/assets.rs),
//   - native scripts expand without the C# field map (acacia-node),
//   - the sole plugin ships with no dylib staged, its `_acacia_scripts_v1`
//     manifest getter surviving the release strip in the host executable's export
//     trie (acacia-runtime's boot-time `dlsym` probe), and
//   - no managed metadata is produced anywhere for a C#-free project.

/// End-to-end: a C#-free `--profile release` build of a single-plugin project stages
/// ZERO managed script artifacts, ships NO dynamically loaded plugin dylib (the
/// plugin is force-linked into the host exe), and leaves the plugin's
/// `_acacia_scripts_v1` manifest getter in the host executable's export trie for
/// the boot-time probe. Booting the product is deliberately out of scope -- a
/// headed run does not belong in CI -- so the assertions stop at build artifacts.
#[test]
#[ignore = "builds a C#-free Rust-script release product end-to-end (nested cargo + \
            static plugin link); set ACACIA_RUST_STATIC_PROJECT_DIR to a C#-free \
            single-native-plugin scaffold and run with --ignored"]
fn rust_static_scripts_pack_and_link_without_managed_artifacts() {
    // Static linking + a release runtime build only exercise the host desktop
    // target; `detect_native_host` returns `Some` only for a desktop platform
    // matching the build host. `None` means there is nothing to link here, so
    // skip rather than fail.
    let Some(host) = TargetPlatform::detect_native_host() else {
        eprintln!("skipping Rust-static E2E: no native desktop host on this machine");
        return;
    };

    let project_dir = std::env::var("ACACIA_RUST_STATIC_PROJECT_DIR").expect(
        "set ACACIA_RUST_STATIC_PROJECT_DIR to a C#-free single-native-plugin scaffold to run \
         the Rust-static scripting E2E test",
    );
    let project_dir =
        std::fs::canonicalize(&project_dir).unwrap_or_else(|_| PathBuf::from(&project_dir));

    // `Release` selects the size-tuned shipping profile. A single native plugin on
    // a host client build is compiled inside the generated host crate's cargo
    // graph (inline single-plugin release static); a cross-compile instead
    // force-links a prebuilt `staticlib`. Either way no dylib is staged and the
    // plugin's `_acacia_scripts_v1` getter lands in the host export trie.
    cmd_build(&project_dir, BuildProfile::Release, host, ImportRole::Client)
        .expect("C#-free Rust-static release build should succeed");

    let ctx = BuildContext::new(&project_dir, BuildProfile::Release, host)
        .expect("rebuilding the build context to resolve output paths");

    // (1) No managed script metadata anywhere in the build output. A C#-free
    // project compiles no `field_map.bin`/`behavior_manifest.json`; their
    // presence would mean a managed compile crept back into the pipeline, whereas
    // the pack step no longer requires them for native scripts.
    let build_files = walk_files(&ctx.build_dir).expect("walk the build output tree");
    for artifact in managed_metadata::RUNTIME_METADATA_ARTIFACTS {
        let offenders: Vec<&PathBuf> = build_files
            .iter()
            .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some(artifact))
            .collect();
        assert!(
            offenders.is_empty(),
            "C#-free build staged managed metadata {artifact}: {offenders:?}"
        );
    }

    // (2) No dynamically loaded plugin dylib: the single plugin is force-linked
    // into the host exe, so `data/plugins` (the dynamic-load staging dir) is
    // never created. A populated one means the build fell off the static path.
    let plugins_dir = ctx.build_dir.join("data").join("plugins");
    let staged_plugin_dylibs = if plugins_dir.is_dir() {
        walk_files(&plugins_dir).expect("walk the staged plugins dir")
    } else {
        Vec::new()
    };
    assert!(
        staged_plugin_dylibs.is_empty(),
        "single-plugin release build staged a dynamic plugin dylib under {}: {:?}",
        plugins_dir.display(),
        staged_plugin_dylibs
    );

    // (3) The linked host executable exists and carries the plugin's
    // `_acacia_scripts_v1` manifest getter in its export trie. The release strip
    // removes the symbol table (`nm` finds nothing) but not the export trie, and
    // the boot-time probe resolves the getter through the trie via `dlsym`.
    let exe = ctx
        .linked_executable_path()
        .expect("desktop host has a linked executable path");
    assert!(
        exe.is_file(),
        "linked executable was not staged at {}",
        exe.display()
    );
    match executable_exports_scripts_symbol(&exe, host) {
        Some(true) => eprintln!(
            "Rust-static E2E OK: {} exports _acacia_scripts_v1, no managed metadata, no staged \
             plugin dylib",
            exe.display()
        ),
        Some(false) => panic!(
            "linked executable {} does not export _acacia_scripts_v1 in its trie; the static \
             plugin's script manifest getter was not retained for the boot probe",
            exe.display()
        ),
        None => eprintln!(
            "Rust-static E2E: no export-trie inspection tool (dyld_info/nm/readelf/dumpbin) on \
             PATH; skipped the symbol assertion (metadata + dylib assertions still enforced)"
        ),
    }
}

/// Best-effort export-trie inspection. Returns `Some(true)` when the host image
/// exports the `acacia_scripts_v1` symbol, `Some(false)` when a tool ran and it
/// is absent, and `None` when no inspection tool is available (graceful degrade:
/// the caller then skips the symbol assertion rather than failing). The symbol is
/// matched as a substring so Mach-O's leading-underscore mangling is irrelevant.
fn executable_exports_scripts_symbol(exe: &std::path::Path, host: TargetPlatform) -> Option<bool> {
    // Per-host inspectors, most specific first. Mach-O's `release` strip drops the
    // symbol table but keeps the export trie, so macOS must read the trie
    // (`dyld_info -exports`), not `nm`.
    let attempts: &[(&str, &[&str])] = match host {
        TargetPlatform::MacOS => &[
            ("xcrun", &["dyld_info", "-exports"]),
            ("dyld_info", &["-exports"]),
        ],
        TargetPlatform::Windows => &[("dumpbin", &["/exports"])],
        // Linux desktop family: dynamic-symbol readers.
        _ => &[
            ("nm", &["-D"]),
            ("readelf", &["--dyn-syms"]),
            ("objdump", &["-T"]),
        ],
    };
    for (tool, args) in attempts {
        let output = std::process::Command::new(tool)
            .args(*args)
            .arg(exe)
            .output();
        match output {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                return Some(stdout.contains("acacia_scripts_v1"));
            }
            // Tool present but errored (wrong format, bad flag): try the next one.
            Ok(_) => continue,
            // Tool absent on PATH: try the next one.
            Err(_) => continue,
        }
    }
    None
}
