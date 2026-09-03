// The differential proof behind replacing the dylib inspection with a JSON
// manifest: one fixture plugin, compiled once, rendered twice.
//
// The ABI path is exactly what the build does today - dlopen the artifact,
// resolve `_acacia_scripts`, register the manifest into host tables. The
// in-graph path is the play child: a binary that statically links the very same
// script source and writes the document with the child's own
// `--emit-script-manifests`, off its own linkme record slices, with no dynamic
// loading anywhere. Both ends run the one renderer in
// `acacia_script_rs::manifest_json`, so a byte difference between the two
// canonical documents means the two ways of learning a plugin's scripts have
// diverged - which is the only thing that could make a consumer reading the
// JSON wrong where dlopening was right.
//
// The two targets are built from a single `cargo build` of a generated package
// whose lib and bin share one `CARGO_CRATE_NAME`, because the derive stamps
// script names and catalog ids from it; a name mismatch would fail the
// comparison for a reason that is not a divergence.

/// The fixture plugin's scripts and data types, `include!`d by both targets.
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

/// The in-graph root: the same scripts, linked into an image whose command line
/// is the play child's own, so what the differential reads back is what the
/// child writes for a project.
///
/// It links the child's manifest half only - `default-features = false`, no
/// engine - because emitting a manifest needs the registry the scripts
/// registered into, not a running world. A served session is therefore the one
/// thing this image refuses.
const MANIFEST_FIXTURE_MAIN: &str = r##"#![allow(dead_code)]

use acacia_play_child::{emit_script_manifests, Command};

include!("scripts.rs");

fn main() -> std::process::ExitCode {
    match Command::parse(std::env::args_os().skip(1)) {
        Ok(Command::EmitScriptManifests(path)) => match emit_script_manifests(&path) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => fail(error.to_string()),
        },
        Ok(Command::Serve) => fail("this image emits manifests and serves nothing".to_string()),
        Err(error) => fail(error.to_string()),
    }
}

fn fail(message: String) -> std::process::ExitCode {
    eprintln!("manifest-fixture: {message}");
    std::process::ExitCode::FAILURE
}
"##;

/// The fixture plugin's manifest, rendered from a compiled artifact over the ABI
/// and emitted by a child image that statically links the identical scripts,
/// must be the same canonical document byte for byte.
///
/// The nested build is a small graph at opt-level 0 in its own target
/// directory - the scripts, the manifest model, and the child's manifest half -
/// so this runs with the rest of the suite rather than behind `--ignored`.
#[test]
fn manifest_differential_agrees_between_the_dylib_and_registry_paths() {
    // Only a desktop host both builds and loads a native plugin dylib; `None`
    // means there is nothing to compare here, so skip rather than fail.
    let Some(host) = TargetPlatform::detect_native_host() else {
        eprintln!("skipping manifest_differential: no native desktop host on this machine");
        return;
    };

    let started = std::time::Instant::now();
    let dir = tempfile::tempdir().expect("a scratch directory for the fixture plugin");
    write_manifest_fixture(dir.path());
    // A target directory private to the fixture: the shared one is locked by the
    // `cargo test` that is running this, and a nested build must never write it.
    let target_dir = dir.path().join("target");
    build_manifest_fixture(dir.path(), &target_dir);
    let built = started.elapsed();

    let artifacts = target_dir.join("debug");
    let dylib = artifacts.join(
        dylib_filename_for_target("manifest-fixture", host).expect("a host plugin dylib name"),
    );
    let binary = artifacts.join(if matches!(host, TargetPlatform::Windows) {
        "manifest-fixture.exe"
    } else {
        "manifest-fixture"
    });

    let from_dylib = with_dylib_script_registries("manifest-fixture", &dylib, |scripts, data| {
        Ok(acacia_script_rs::ScriptManifestJson::from_registries(
            scripts, data,
        ))
    })
    .expect("the fixture plugin's manifest must register over the ABI")
    .to_canonical_json()
    .expect("the ABI-side document must render");

    // The child writes the document rather than printing it, so what is
    // compared is the artifact a consumer reads, not a rendering of it.
    let emitted = dir.path().join("manifests/scripts.json");
    let output = std::process::Command::new(&binary)
        .arg("--emit-script-manifests")
        .arg(&emitted)
        .output()
        .unwrap_or_else(|error| panic!("running {}: {error}", binary.display()));
    assert!(
        output.status.success(),
        "{} exited with {}:\n{}",
        binary.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let from_registry = std::fs::read_to_string(&emitted).unwrap_or_else(|error| {
        panic!(
            "reading the document the child emitted at {}: {error}",
            emitted.display()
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
    eprintln!(
        "manifest_differential: {} identical bytes from the dylib and the child; fixture build \
         {:.1}s, test {:.1}s",
        from_dylib.len(),
        built.as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
}

/// Generate the fixture package: one lib target (the plugin artifact) and one
/// bin target (a stand-in child image) over one shared source file.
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
             [lib]\nname = \"manifest_fixture\"\ncrate-type = [\"cdylib\"]\n\n\
             [[bin]]\nname = \"manifest-fixture\"\npath = \"src/main.rs\"\n\n\
             [profile.dev]\ndebug = false\nincremental = false\n\n\
             [dependencies]\n\
             acacia-core = {{ path = \"{core}\", default-features = false }}\n\
             acacia-play-child = {{ path = \"{play_child}\", default-features = false }}\n\
             acacia-script-rs = {{ path = \"{script_rs}\" }}\n\
             acacia-scripting-core = {{ path = \"{scripting_core}\", default-features = false }}\n",
            core = crates.join("acacia-core").display(),
            play_child = crates.join("acacia-play-child").display(),
            script_rs = crates.join("acacia-script-rs").display(),
            scripting_core = crates.join("acacia-scripting-core").display(),
        ),
    )
    .expect("the fixture manifest");
    std::fs::write(src.join("scripts.rs"), MANIFEST_FIXTURE_SCRIPTS).expect("the fixture scripts");
    std::fs::write(src.join("lib.rs"), MANIFEST_FIXTURE_LIB).expect("the fixture lib root");
    std::fs::write(src.join("main.rs"), MANIFEST_FIXTURE_MAIN).expect("the fixture bin root");
    // Resolve against the versions this checkout already has on disk, so the
    // offline build below needs nothing the workspace build did not need.
    let lock = workspace_root().join("Cargo.lock");
    if lock.is_file() {
        let _ = std::fs::copy(&lock, dir.join("Cargo.lock"));
    }
}

/// Build both fixture targets.
///
/// The preferred build is hermetic: the workspace's own lock file, resolved
/// offline against what this checkout already has on disk. If that lock does
/// not survive resolution of this much smaller graph, fall back to a plain
/// resolve rather than failing the differential on a packaging detail.
fn build_manifest_fixture(dir: &Path, target_dir: &Path) {
    let (ok, first) = run_fixture_cargo(dir, target_dir, true);
    if ok {
        return;
    }
    let _ = std::fs::remove_file(dir.join("Cargo.lock"));
    let (ok, second) = run_fixture_cargo(dir, target_dir, false);
    assert!(
        ok,
        "building the manifest fixture plugin failed.\n--- offline, workspace lock ---\n{first}\
         \n--- resolved afresh ---\n{second}"
    );
}

/// One `cargo build` of the fixture package. The output is captured and dropped
/// on success on purpose: a nested build's own diagnostics must never land in
/// this suite's log, where they would read as warnings from this crate.
fn run_fixture_cargo(dir: &Path, target_dir: &Path, offline: bool) -> (bool, String) {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut command = std::process::Command::new(cargo);
    command.arg("build");
    if offline {
        command.arg("--offline");
    }
    let output = command
        .args(["--lib", "--bins"])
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
