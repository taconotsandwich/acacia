// Gated end-to-end coverage for the C#-free Rust-script embedded-host pipeline.
//
// This drives real desktop development and release builds (nested cargo runtime
// builds that embed the project's Rust scripts) and then boots what they linked, so
// it is `#[ignore]`d and additionally gated on
// `ACACIA_RUST_EMBEDDED_PROJECT_DIR`. `cargo test -p acacia-build` therefore
// stays fast by default; run it explicitly against a scaffolded project:
//
//   ACACIA_RUST_EMBEDDED_PROJECT_DIR=/path/to/project \
//     cargo test -p acacia-build --lib rust_embedded -- --ignored --nocapture
//
// `ACACIA_RUST_EMBEDDED_PROJECT_DIR` must point at a C#-free project: no `.csproj`,
// and `[engine.packages]` that include `acacia-platform-build`, the host platform
// package, and `acacia-script-rs` but NOT `acacia-script-cs`. It must declare
// one or more `[native_plugins]` entries whose crates expose a `#[script]`.
//
// The plugin is compiled as a path dependency inside the generated
// `acacia-runtime-host` cargo graph. The assertions lock the decoupling fixes
// against regression:
//   - pure-Rust node files pack with no `field_map.bin` (build/assets.rs),
//   - native scripts expand without the C# field map (acacia-node),
//   - no managed metadata is produced anywhere for a C#-free project,
//   - every plugin ships with no dylib staged, and
//   - the host, booted headless, wires every plugin's `#[script]` types in.
//
// The last one is the load-bearing assertion. The host reaches its embedded
// plugin through `extern crate` and the plugin's `#[used]` record slices alone:
// no symbol is rooted, exported or probed by name any more. A fat-LTO link that
// dropped those records would still boot, still return `Ok`, and simply
// register zero scripts, so a build-artifact assertion (which symbols the
// executable exports) cannot tell the two apart. Only the running product can,
// which is why this observes its boot log rather than its symbol table.
//
// That log line is a `tracing::info!`, so the project's
// `[build.features] tracing_level` has to leave `info` compiled in. The default
// (`trace`) does; the test asserts it rather than quietly proving nothing.

/// End-to-end: C#-free development and release builds of a Rust-script project
/// stages ZERO managed script artifacts, ships NO dynamically loaded plugin
/// dylib (the plugin is embedded into the host exe), and the executable it
/// links boots headless and wires at least one native Rust script from every
/// plugin it embeds.
#[test]
#[ignore = "builds and boots C#-free Rust-script products end-to-end (nested cargo + \
            embedded host); set ACACIA_RUST_EMBEDDED_PROJECT_DIR to a C#-free \
            Rust-script scaffold and run with --ignored"]
fn rust_embedded_scripts_pack_link_and_wire_into_the_booted_host() {
    // Embedded release plugins only exercise the host desktop
    // target; `detect_native_host` returns `Some` only for a desktop platform
    // matching the build host. `None` means there is nothing to link here, so
    // skip rather than fail.
    let Some(host) = TargetPlatform::detect_native_host() else {
        eprintln!("skipping Rust-embedded E2E: no native desktop host on this machine");
        return;
    };

    let project_dir = std::env::var("ACACIA_RUST_EMBEDDED_PROJECT_DIR").expect(
        "set ACACIA_RUST_EMBEDDED_PROJECT_DIR to a C#-free Rust-script scaffold to run \
         the Rust-embedded scripting E2E test",
    );
    let project_dir =
        std::fs::canonicalize(&project_dir).unwrap_or_else(|_| PathBuf::from(&project_dir));

    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert_rust_embedded_product(&project_dir, profile, host);
    }
}

fn assert_rust_embedded_product(project_dir: &Path, profile: BuildProfile, host: TargetPlatform) {
    eprintln!("Rust-embedded E2E: building {profile:?}");
    cmd_build(project_dir, profile, host, RuntimeRole::Client)
        .expect("C#-free Rust-embedded build should succeed");

    let ctx = BuildContext::new(project_dir, profile, host, RuntimeRole::Client, None)
        .expect("rebuilding the build context to resolve output paths");

    // (1) No managed script metadata anywhere in the build output. A C#-free
    // project compiles no `field_map.bin`/`behavior_manifest.json`; their
    // presence would mean a managed compile crept back into the pipeline, whereas
    // the pack step no longer requires them for native scripts.
    let build_files =
        walk_files(ctx.paths.product_dir(), WalkOptions::default()).expect("walk the build output tree");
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

    // (2) No dynamically loaded plugin dylib: every plugin is embedded in
    // the host cargo graph, so `data/plugins` is never populated.
    let plugins_dir = ctx.paths.product_dir().join("data").join("plugins");
    let staged_plugin_dylibs = if plugins_dir.is_dir() {
        walk_files(&plugins_dir, WalkOptions::default()).expect("walk the staged plugins dir")
    } else {
        Vec::new()
    };
    assert!(
        staged_plugin_dylibs.is_empty(),
        "{profile:?} build staged a dynamic plugin dylib under {}: {:?}",
        plugins_dir.display(),
        staged_plugin_dylibs
    );

    // (3) The linked host exists, boots, and reports what it wired.
    let exe = ctx
        .paths.linked_executable()
        .expect("desktop host has a linked executable path");
    assert!(
        exe.is_file(),
        "linked executable was not staged at {}",
        exe.display()
    );
    let data_dir = ctx.paths.product_dir().join("data");
    assert!(
        data_dir.is_dir(),
        "the build staged no data directory at {}",
        data_dir.display()
    );
    assert!(
        matches!(
            ctx.manifest.build.features.tracing_level,
            acacia_project::manifest::TracingLevel::Info
                | acacia_project::manifest::TracingLevel::Debug
                | acacia_project::manifest::TracingLevel::Trace
        ),
        "the scaffold compiles `info!` out ([build.features] tracing_level = \"{}\"), so the boot \
         line this test reads would never be emitted; raise it to at least \"info\"",
        ctx.manifest.build.features.tracing_level.as_str()
    );

    let (status, output) =
        boot_headless_host_once(&exe, &data_dir, std::time::Duration::from_secs(300));
    assert!(
        status.success(),
        "the linked host exited with {status}\n{output}"
    );
    let wired = output
        .lines()
        .find(|line| line.contains("native Rust script(s)"))
        .unwrap_or_else(|| {
            panic!(
                "{} booted without reporting any wired native Rust scripts\n{output}",
                exe.display()
            )
        });
    eprintln!("Rust-embedded E2E boot line: {wired}");

    // Every plugin the host embeds wired at least one script. The build records
    // the embedded set in the runtime manifest it ships, and each script's name
    // is `<library ident>::<Type>`, so the boot line attributes scripts to
    // plugins on its own.
    let manifest_bytes =
        std::fs::read(data_dir.join("runtime.bin")).expect("read the staged runtime manifest");
    let runtime_manifest = acacia_loader::binary_manifest::from_bytes(&manifest_bytes)
        .expect("decode the staged runtime manifest");
    assert!(
        !runtime_manifest.embedded_native_plugins.is_empty(),
        "the {profile:?} build embedded no native plugin, so this test proved nothing"
    );
    let plugins = acacia_project::native_plugins::resolve_native_plugins(
        project_dir,
        &ctx.manifest,
        None,
        &|| false,
    )
    .expect("resolve the project's declared native plugins");
    assert_eq!(
        runtime_manifest.embedded_native_plugins.len(),
        plugins.len(),
        "the {profile:?} host must retain every declared script crate"
    );
    for key in &runtime_manifest.embedded_native_plugins {
        let plugin = plugins
            .iter()
            .find(|plugin| &plugin.declared.key == key)
            .unwrap_or_else(|| {
                panic!(
                    "the runtime manifest names an embedded plugin '{key}' the project does not \
                     declare"
                )
            });
        let prefix = format!("{}::", plugin.declared.library_name);
        let wired_here = wired.matches(&prefix).count();
        assert!(
            wired_here > 0,
            "embedded plugin '{key}' wired no native Rust script into the booted host: {wired}"
        );
        eprintln!(
            "Rust-embedded E2E: embedded plugin '{key}' wired {wired_here} native Rust script(s) \
             named `{prefix}*`"
        );
    }
}

/// Run the linked host once and return its exit status with everything it wrote
/// to stdout and stderr.
///
/// `ACACIA_DATA_DIR` points the runtime at the built data directory, which does
/// not sit beside the linked executable, and `RUST_LOG` pins the level so an
/// inherited environment cannot filter the boot line away. Both pipes are
/// drained by their own thread, so a chatty boot cannot deadlock on a full pipe.
/// A headless product runs a single frame and exits, so outliving `timeout` is a
/// failure rather than a slow pass: the child is killed and the captured output
/// reported.
fn boot_headless_host_once(
    exe: &Path,
    data_dir: &Path,
    timeout: std::time::Duration,
) -> (std::process::ExitStatus, String) {
    fn drain<R: std::io::Read + Send + 'static>(mut stream: R) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut stream, &mut text);
            text
        })
    }

    let mut child = std::process::Command::new(exe)
        .env("ACACIA_DATA_DIR", data_dir)
        .env("RUST_LOG", "info")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("failed to run {}: {error}", exe.display()));
    let stdout = drain(child.stdout.take().expect("the child's stdout is piped"));
    let stderr = drain(child.stderr.take().expect("the child's stderr is piped"));

    let deadline = std::time::Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().expect("poll the booted host") {
            Some(status) => break status,
            None if std::time::Instant::now() >= deadline => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().expect("reap the timed-out host");
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };

    let mut output = stdout.join().unwrap_or_default();
    output.push_str(&stderr.join().unwrap_or_default());
    assert!(
        !timed_out,
        "{} did not exit within {timeout:?}\n{output}",
        exe.display()
    );
    (status, output)
}
