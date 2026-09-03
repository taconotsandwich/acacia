// The differential proof behind replacing the dylib inspection with a JSON
// manifest: one fixture plugin, compiled once, rendered twice.
//
// The ABI path is what the build used to do - dlopen the artifact, resolve
// `_acacia_scripts`, register the manifest into host tables - and it survives
// only here, as this test's own truth. The document path is the production one:
// `script_manifest_inspect` generates an image that links the very same plugin
// crate, runs it with the play child's `--emit-script-manifests`, and reads back
// what it wrote off its own linkme record slices, with no dynamic loading
// anywhere. Both ends run the one renderer in
// `acacia_script_rs::manifest_json`, so a byte difference between the two
// canonical documents means the two ways of learning a plugin's scripts have
// diverged - which is the only thing that could make a consumer reading the
// JSON wrong where dlopening was right.
//
// The fixture is a plugin crate and nothing else: one source file behind a
// `["cdylib", "rlib"]` library, so the ABI side loads the cdylib and the
// generated image links the rlib. Both are built for the same explicit target
// triple into the fixture's own target directory - the one the inspection build
// uses - so the engine closure is compiled once for the whole test.

/// The fixture plugin's scripts and data types.
const MANIFEST_FIXTURE_SCRIPTS: &str = r##"
use acacia_core::AssetRef;
use acacia_script_rs::{data, script, NodeRef, OnDestroy, ScriptCtx, Start, Update};
use acacia_scripting_core::glam::Vec3;

/// A data-asset type with non-trivial defaults. It is the target of the
/// authored `AssetRef` field below, so it is also where that field's
/// `asset_type` and this type's catalog id come from.
#[data]
struct WeaponStats {
    #[field]
    damage: f32,
    #[field]
    title: String,
    #[field]
    critical: bool,
    #[field]
    levels: Vec<u32>,
    revision: u8,
}

impl Default for WeaponStats {
    fn default() -> Self {
        Self {
            damage: 12.5,
            title: "starter".to_string(),
            critical: true,
            levels: vec![2, 5],
            revision: 7,
        }
    }
}

/// A data type with no authored fields, so an empty field list has to stay
/// distinguishable from an absent one.
#[data]
#[derive(Default)]
struct Ammo {
    rounds: u16,
}

/// Three callbacks, an authored execution order, and one field of every shape
/// the consumers read: scalars, a string, a vector, both reference kinds, and
/// two list flavours. Every field whose type has a meaningful non-zero value
/// carries one, so the baked defaults blob is exercised rather than merely
/// present; the two references have only their unset spelling.
#[script(execution_order(-3))]
#[derive(Clone)]
struct Loadout {
    #[field]
    enabled: bool,
    #[field]
    tier: i32,
    #[field]
    speed: f32,
    #[field]
    label: String,
    #[field]
    origin: Vec3,
    #[field]
    target: NodeRef,
    #[field]
    stats: AssetRef<WeaponStats>,
    #[field]
    waypoints: Vec<Vec3>,
    #[field]
    tags: Vec<String>,
    internal: u8,
}

impl Default for Loadout {
    fn default() -> Self {
        Self {
            enabled: true,
            tier: -2,
            speed: 4.25,
            label: "hero".to_string(),
            origin: Vec3::new(1.0, 2.0, 3.0),
            target: NodeRef::default(),
            stats: AssetRef::default(),
            waypoints: vec![Vec3::ZERO, Vec3::new(0.5, 0.0, -1.5)],
            tags: vec!["alpha".to_string(), "beta".to_string()],
            internal: 9,
        }
    }
}

impl Start for Loadout {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.tier += 1;
    }
}

impl Update for Loadout {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.speed += 1.0;
    }
}

impl OnDestroy for Loadout {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.enabled = false;
    }
}

/// The resource and event types the access list below names. The derive bakes
/// one layout claim per resource/event entry, so those names must resolve to
/// real types; the component axes stay name-only.
struct Clock {
    _elapsed: f64,
}

struct Score {
    _points: u64,
}

struct Bumped {
    _by: u32,
}

/// Declares access on all five axes and implements no callback, so the document
/// has to carry the access lists and the baked layout claims.
#[script(access(
    read(Position, Velocity),
    write(Health),
    resource_read(Clock),
    resource_write(Score),
    event_read(Bumped)
))]
#[derive(Default, Clone)]
struct Watcher {
    #[field]
    seen: u32,
}

/// No callbacks, no access, no fields. It sorts first by name while registering
/// last, so it also witnesses that the document orders by name rather than by
/// however the registry happened to iterate.
#[script]
#[derive(Default, Clone)]
struct Beacon {
    _pad: u8,
}
"##;

/// The cdylib root: the same scripts plus the exported ABI symbol.
const MANIFEST_FIXTURE_LIB: &str = r##"#![allow(dead_code)]

use acacia_script_rs::export_scripts;

include!("scripts.rs");

export_scripts!();
"##;

/// The fixture plugin's manifest, rendered from a compiled artifact over the ABI
/// and published by the image the build generates for that same plugin crate,
/// must be the same canonical document byte for byte.
///
/// The nested builds are a small graph in a target directory private to the
/// fixture - the scripts, the manifest model, and the child's manifest half -
/// so this runs with the rest of the suite rather than behind `--ignored`.
#[test]
fn manifest_differential_agrees_between_the_dylib_and_registry_paths() {
    // Only a desktop host both builds and loads a native plugin dylib; `None`
    // means there is nothing to compare here, so skip rather than fail.
    let Some(host) = TargetPlatform::detect_native_host() else {
        eprintln!("skipping manifest_differential: no native desktop host on this machine");
        return;
    };

    let triple = host
        .fixed_rust_target()
        .expect("native desktop hosts have fixed Rust targets");

    let started = std::time::Instant::now();
    let dir = tempfile::tempdir().expect("a scratch directory for the fixture plugin");
    write_manifest_fixture(dir.path());
    // A target directory private to the fixture: the shared one is locked by the
    // `cargo test` that is running this, and a nested build must never write it.
    // The inspection build below writes the same one, under the same explicit
    // target triple, so the engine closure is compiled once between them.
    let target_dir = dir.path().join("target");
    build_manifest_fixture(dir.path(), &target_dir, triple);
    let built = started.elapsed();

    let dylib = target_dir.join(triple).join("debug").join(
        dylib_filename_for_target("manifest-fixture", host).expect("a host plugin dylib name"),
    );
    let from_dylib = with_dylib_script_registries("manifest-fixture", &dylib, |scripts, data| {
        Ok(acacia_script_rs::ScriptManifestJson::from_registries(
            scripts, data,
        ))
    })
    .expect("the fixture plugin's manifest must register over the ABI")
    .to_canonical_json()
    .expect("the ABI-side document must render");

    // The production path, entered where a project build enters it: the plugin
    // crate directory. It generates the inspection image, builds it, runs it,
    // and hands back the document the image wrote - so what is compared is the
    // artifact a consumer reads, not a rendering of it.
    let inspected = script_manifest_inspect::inspect_plugin_script_manifest(
        &manifest_fixture_plugin(dir.path()),
        host,
        triple,
        "debug",
        false,
        false,
    )
    .expect("the build must publish the fixture plugin's script manifest");
    let from_registry = std::fs::read_to_string(&inspected.document).unwrap_or_else(|error| {
        panic!(
            "reading the document the inspection image emitted at {}: {error}",
            inspected.document.display()
        )
    });

    // Two empty documents would compare equal and prove nothing.
    for expected in [
        "manifest_fixture::Beacon",
        "manifest_fixture::Loadout",
        "manifest_fixture::Watcher",
        "manifest_fixture::WeaponStats",
        "manifest_fixture.weaponstats",
    ] {
        assert!(
            from_dylib.contains(expected),
            "the ABI-side document is missing {expected}:\n{from_dylib}"
        );
    }

    assert!(
        from_dylib == from_registry,
        "the two manifest paths disagree:\n{}",
        canonical_json_diff(&from_dylib, &from_registry)
    );

    // The build consumes a projection of the document rather than the text, so
    // check that the one authored `NodeRef` field survives the round trip.
    assert_eq!(
        inspected
            .reference_fields
            .fields("manifest_fixture::Loadout"),
        Some(&[acacia_scripting_core::ScriptReferenceField::direct("target")][..]),
        "the document's node-reference projection is what the build merges"
    );

    eprintln!(
        "manifest_differential: {} identical bytes from the dylib and the inspection image; \
         fixture build {:.1}s, test {:.1}s",
        from_dylib.len(),
        built.as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
}

/// The fixture plugin as the build resolves it out of a project manifest.
fn manifest_fixture_plugin(dir: &Path) -> acacia_project::native_plugins::ResolvedNativePlugin {
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).expect("the fixture manifest");
    acacia_project::native_plugins::ResolvedNativePlugin {
        key: "manifest-fixture".to_string(),
        package_name: "manifest-fixture".to_string(),
        library_name: "manifest_fixture".to_string(),
        crate_dir: dir.to_path_buf(),
        cargo_manifest: toml::from_str(&manifest).expect("the fixture manifest parses"),
    }
}

/// Generate the fixture package: a plugin crate whose library is both the
/// `cdylib` the ABI side loads and the `rlib` the generated inspection image
/// links, so one compilation of one source file serves both ends.
///
/// It carries no `[profile.*]` of its own: the inspection crate the build
/// generates carries none either, and two different profiles over one target
/// directory would compile the shared engine crates twice.
fn write_manifest_fixture(dir: &Path) {
    let crates = workspace_root().join("crates");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).expect("the fixture source directory");
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"manifest-fixture\"\nversion = \"0.1.0\"\n\
             edition = \"2021\"\npublish = false\n\n\
             [workspace]\n\n\
             [lib]\nname = \"manifest_fixture\"\ncrate-type = [\"cdylib\", \"rlib\"]\n\n\
             [dependencies]\n\
             acacia-core = {{ path = \"{core}\", default-features = false }}\n\
             acacia-script-rs = {{ path = \"{script_rs}\" }}\n\
             acacia-scripting-core = {{ path = \"{scripting_core}\", default-features = false }}\n",
            core = crates.join("acacia-core").display(),
            script_rs = crates.join("acacia-script-rs").display(),
            scripting_core = crates.join("acacia-scripting-core").display(),
        ),
    )
    .expect("the fixture manifest");
    std::fs::write(src.join("scripts.rs"), MANIFEST_FIXTURE_SCRIPTS).expect("the fixture scripts");
    std::fs::write(src.join("lib.rs"), MANIFEST_FIXTURE_LIB).expect("the fixture lib root");
    // Resolve against the versions this checkout already has on disk, so the
    // offline build below needs nothing the workspace build did not need.
    let lock = workspace_root().join("Cargo.lock");
    if lock.is_file() {
        let _ = std::fs::copy(&lock, dir.join("Cargo.lock"));
    }
}

/// Build the fixture library.
///
/// The preferred build is hermetic: the workspace's own lock file, resolved
/// offline against what this checkout already has on disk. If that lock does
/// not survive resolution of this much smaller graph, fall back to a plain
/// resolve rather than failing the differential on a packaging detail. The lock
/// that survives is the one the inspection build inherits from the plugin.
fn build_manifest_fixture(dir: &Path, target_dir: &Path, triple: &str) {
    let (ok, first) = run_fixture_cargo(dir, target_dir, triple, true);
    if ok {
        return;
    }
    let _ = std::fs::remove_file(dir.join("Cargo.lock"));
    let (ok, second) = run_fixture_cargo(dir, target_dir, triple, false);
    assert!(
        ok,
        "building the manifest fixture plugin failed.\n--- offline, workspace lock ---\n{first}\
         \n--- resolved afresh ---\n{second}"
    );
}

/// One `cargo build` of the fixture package. The output is captured and dropped
/// on success on purpose: a nested build's own diagnostics must never land in
/// this suite's log, where they would read as warnings from this crate.
fn run_fixture_cargo(
    dir: &Path,
    target_dir: &Path,
    triple: &str,
    offline: bool,
) -> (bool, String) {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut command = std::process::Command::new(cargo);
    command.arg("build");
    if offline {
        command.arg("--offline");
    }
    let output = command
        .args(["--lib", "--target", triple])
        .current_dir(dir)
        // The suite's own target directory is held by the `cargo test` running
        // this; the fixture gets a private one inside its scratch directory.
        .env("CARGO_TARGET_DIR", target_dir)
        .output()
        .expect("cargo must be runnable to build the fixture plugin");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.success(), log)
}

/// A readable account of where two canonical documents part company: the line
/// counts, then the differing lines side by side, capped so that a wholesale
/// mismatch stays legible.
fn canonical_json_diff(dylib: &str, registry: &str) -> String {
    let left: Vec<&str> = dylib.lines().collect();
    let right: Vec<&str> = registry.lines().collect();
    let mut report = format!(
        "dylib path: {} lines, registry path: {} lines\n",
        left.len(),
        right.len()
    );
    let mut shown = 0;
    for index in 0..left.len().max(right.len()) {
        let (l, r) = (
            left.get(index).copied().unwrap_or("<no such line>"),
            right.get(index).copied().unwrap_or("<no such line>"),
        );
        if l == r {
            continue;
        }
        if shown == 40 {
            report.push_str("... further differences elided\n");
            break;
        }
        shown += 1;
        report.push_str(&format!("{:>5} - dylib:    {l}\n", index + 1));
        report.push_str(&format!("{:>5} + registry: {r}\n", index + 1));
    }
    report
}

/// Read `path`'s exported script manifest and hand the registered host tables to
/// `extract`.
///
/// The build's own dlopen, kept here as this test's truth after production
/// stopped needing it. It loads the artifact, resolves the canonical manifest
/// getter, registers both record sections into fresh host tables, and lets the
/// caller take an *owned* projection of them. The library handle is dropped only
/// after that projection exists, so no thunk pointer the tables hold is ever
/// read once its code is unmapped.
fn with_dylib_script_registries<T>(
    plugin_name: &str,
    path: &Path,
    extract: impl FnOnce(
        &acacia_script_rs::NativeScriptRegistry,
        &acacia_script_rs::NativeDataRegistry,
    ) -> Result<T, CliError>,
) -> Result<T, CliError> {
    use acacia_script_rs::{
        register_native_manifest, NativeDataRegistry, NativeScriptRegistry, ScriptManifest,
        ScriptsManifestFn, SCRIPTS_MANIFEST_SYMBOL, SCRIPTS_MANIFEST_SYMBOL_STR,
    };

    if !path.is_file() {
        return Err(CliError::Other(format!(
            "native Rust-script plugin '{plugin_name}' artifact is missing at {}",
            path.display()
        )));
    }

    // SAFETY: the just-built artifact remains present and loaded for the whole
    // inspection. The plugin ABI fixes the symbol's function signature.
    let library = unsafe { libloading::Library::new(path) }.map_err(|error| {
        CliError::Other(format!(
            "failed to inspect native Rust-script plugin '{plugin_name}' at {}: {error}",
            path.display()
        ))
    })?;
    // SAFETY: script plugins declare the canonical manifest symbol through
    // `export_scripts!`; the exact ABI type is shared with the runtime.
    let getter = unsafe { library.get::<ScriptsManifestFn>(SCRIPTS_MANIFEST_SYMBOL) }.map_err(
        |error| {
            CliError::Other(format!(
                "native Rust-script plugin '{plugin_name}' does not export {SCRIPTS_MANIFEST_SYMBOL_STR}: {error}"
            ))
        },
    )?;
    // SAFETY: the ABI getter returns a pointer to the plugin's static manifest.
    let manifest_ptr = unsafe { getter() };
    if manifest_ptr.is_null() {
        return Err(CliError::Other(format!(
            "native Rust-script plugin '{plugin_name}' returned a null script manifest"
        )));
    }
    // SAFETY: the non-null pointer is governed by the plugin ABI and remains
    // live while `library` is held in this function.
    let manifest: &ScriptManifest = unsafe { &*manifest_ptr };
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    // SAFETY: the manifest and all of its static slices remain live while the
    // library handle above is held. The plugin ABI requires every represented
    // script to be Send + Sync + 'static with matching layout and lifecycle
    // glue. The registries are dropped before the library and no ECS columns are
    // created here, so every retained thunk remains callable for its full use.
    unsafe { register_native_manifest(&mut scripts, &mut data, manifest, None) }.map_err(
        |error| {
            CliError::Other(format!(
                "native Rust-script plugin '{plugin_name}' has invalid metadata: {error}"
            ))
        },
    )?;
    extract(&scripts, &data)
}
