use super::*;

/// The workspace of `members`, each a folder under `crates/` and the rest
/// of its manifest after `[package]`, in a root that is not on disk.
fn workspace(members: &[(&str, &str)]) -> Result<CargoWorkspace, CargoWorkspaceError> {
    workspace_with_root("", members)
}

fn workspace_with_root(extra: &str, members: &[(&str, &str)]) -> Result<CargoWorkspace, CargoWorkspaceError> {
    CargoWorkspace::fixture(extra, members)
}

fn selection(default_features: bool, all_features: bool, features: &[&str]) -> FeatureSelection {
    FeatureSelection {
        default_features,
        all_features,
        features: features.iter().map(|feature| (*feature).to_owned()).collect(),
    }
}

fn compiled(
    workspace: &CargoWorkspace,
    selected: &[&str],
    selection: &FeatureSelection,
    dev_dependencies: bool,
) -> Vec<String> {
    workspace
        .compiled_crates(selected, selection, dev_dependencies)
        .unwrap()
        .into_keys()
        .collect()
}

fn features_of(workspace: &CargoWorkspace, selected: &[&str], selection: &FeatureSelection, name: &str) -> Vec<String> {
    workspace
        .compiled_crates(selected, selection, false)
        .unwrap()
        .remove(name)
        .unwrap_or_default()
        .into_iter()
        .collect()
}

#[test]
fn non_optional_edges_build_and_optional_ones_wait_for_a_feature() {
    let workspace = workspace(&[
        (
            "app",
            r#"
[dependencies]
core = { path = "../core" }
audio = { path = "../audio", optional = true }

[build-dependencies]
generator = { path = "../generator" }

[dev-dependencies]
fixture = { path = "../fixture" }
"#,
        ),
        (
            "core",
            r#"
[dev-dependencies]
bench-only = { path = "../bench-only" }
"#,
        ),
        ("audio", ""),
        ("generator", ""),
        ("fixture", ""),
        ("bench-only", ""),
    ])
    .unwrap();
    let defaults = FeatureSelection::default();

    assert_eq!(
        compiled(&workspace, &["app"], &defaults, false),
        ["app", "core", "generator"]
    );
    assert_eq!(
        compiled(&workspace, &["app"], &selection(true, false, &["audio"]), false),
        ["app", "audio", "core", "generator"],
        "an optional dependency no feature names with `dep:` is a feature"
    );
    assert_eq!(
        compiled(&workspace, &["app"], &defaults, true),
        ["app", "core", "fixture", "generator"],
        "tests build the selected crate's development dependencies, not its dependencies' ones"
    );
}

#[test]
fn dep_strong_and_weak_values_turn_dependencies_on_as_cargo_does() {
    let workspace = workspace(&[
        (
            "host",
            r#"
[features]
default = ["full"]
full = ["dep:audio", "render/gpu"]
ffi = ["audio?/ffi", "render?/ffi"]

[dependencies]
audio = { path = "../audio", optional = true }
render = { path = "../render", optional = true }
"#,
        ),
        (
            "render",
            r#"
[features]
gpu = ["dep:gpu"]
ffi = []

[dependencies]
gpu = { path = "../gpu", optional = true }
"#,
        ),
        (
            "audio",
            r#"
[features]
ffi = []
"#,
        ),
        ("gpu", ""),
    ])
    .unwrap();

    assert_eq!(
        compiled(&workspace, &["host"], &FeatureSelection::default(), false),
        ["audio", "gpu", "host", "render"]
    );
    assert_eq!(
        compiled(&workspace, &["host"], &selection(false, false, &["ffi"]), false),
        ["host"],
        "a weak `dependency?/feature` turns no dependency on"
    );
    let ffi_and_gpu = selection(false, false, &["ffi", "render/gpu"]);
    assert_eq!(
        compiled(&workspace, &["host"], &ffi_and_gpu, false),
        ["gpu", "host", "render"]
    );
    assert_eq!(
        features_of(&workspace, &["host"], &ffi_and_gpu, "render"),
        ["ffi", "gpu"],
        "a weak value applies once something else turns its dependency on"
    );
    assert_eq!(
        features_of(&workspace, &["host"], &selection(false, true, &[]), "audio"),
        ["ffi"]
    );
}

#[test]
fn edge_default_features_and_features_unify_per_crate() {
    let workspace = workspace(&[
        (
            "lean",
            r#"
[dependencies]
lib = { path = "../lib", default-features = false, features = ["extra"] }
"#,
        ),
        (
            "full",
            r#"
[dependencies]
lib = { path = "../lib" }
"#,
        ),
        (
            "lib",
            r#"
[features]
default = ["heavy"]
heavy = ["dep:heavy"]
extra = []

[dependencies]
heavy = { path = "../heavy", optional = true }
"#,
        ),
        ("heavy", ""),
    ])
    .unwrap();
    let defaults = FeatureSelection::default();

    assert_eq!(compiled(&workspace, &["lean"], &defaults, false), ["lean", "lib"]);
    assert_eq!(
        compiled(&workspace, &["lean", "full"], &defaults, false),
        ["full", "heavy", "lean", "lib"]
    );
    assert_eq!(
        features_of(&workspace, &["lean", "full"], &defaults, "lib"),
        ["default", "extra", "heavy"]
    );
}

#[test]
fn renamed_and_target_specific_edges_resolve_by_path() {
    let workspace = workspace(&[
        (
            "facade",
            r#"
[features]
cloth = ["dep:cloth-runtime"]

[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
cloth-runtime = { package = "cloth", path = "../cloth", optional = true }
"#,
        ),
        ("cloth", ""),
    ])
    .unwrap();

    assert_eq!(
        compiled(&workspace, &["facade"], &FeatureSelection::default(), false),
        ["facade"]
    );
    assert_eq!(
        compiled(&workspace, &["facade"], &selection(true, false, &["cloth"]), false),
        ["cloth", "facade"]
    );
}

#[test]
fn command_features_reach_the_selected_crates_that_have_them() {
    let workspace = workspace(&[
        (
            "a",
            r#"
[features]
own = []

[dependencies]
c = { path = "../c" }
"#,
        ),
        (
            "b",
            r#"
[features]
shared = ["dep:c"]

[dependencies]
c = { path = "../c", optional = true }
"#,
        ),
        (
            "c",
            r#"
[features]
deep = []
"#,
        ),
    ])
    .unwrap();

    assert_eq!(
        compiled(&workspace, &["b"], &selection(true, false, &["shared"]), false),
        ["b", "c"]
    );
    assert_eq!(
        features_of(&workspace, &["a", "b"], &selection(true, false, &["c/deep"]), "c"),
        ["deep"],
        "a dependency's feature reaches it through the selected crates that have it"
    );
    assert_eq!(
        features_of(&workspace, &["a", "b"], &selection(true, false, &["a/own"]), "a"),
        ["own"]
    );
    for (features, error) in [
        (["missing"], "no selected crate has feature missing"),
        (["d/x"], "no selected crate has dependency d"),
        (["c/missing"], "c has no feature missing"),
    ] {
        assert_eq!(
            workspace
                .compiled_crates(&["a"], &selection(true, false, &features), false)
                .unwrap_err()
                .to_string(),
            error
        );
    }
    assert!(matches!(
        workspace.compiled_crates(&["z"], &FeatureSelection::default(), false),
        Err(CargoWorkspaceError::UnknownMember { ref name }) if name == "z"
    ));
}

#[test]
fn the_root_manifest_lists_its_members_one_by_one() {
    assert!(matches!(
        workspace_with_root(
            "[workspace.dependencies]\nshared = { path = \"crates/shared\" }\n",
            &[("shared", "")]
        ),
        Err(CargoWorkspaceError::WorkspaceDependencyPath { ref dependency, .. }) if dependency == "shared"
    ));
    let root = Path::new("/fixture");
    let globbed = CargoWorkspace::read_with(root, |_| Ok("[workspace]\nmembers = [\"crates/*\"]\n".to_owned()));
    assert!(matches!(
        globbed,
        Err(CargoWorkspaceError::InvalidWorkspaceMember { .. })
    ));
}

#[test]
fn crates_inside_the_root_that_members_reach_by_path_are_members_too() {
    let root = Path::new("/fixture");
    let files = BTreeMap::from([
        (root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/app\"]\n"),
        (
            root.join("crates/app/Cargo.toml"),
            r#"
[package]
name = "app"

[dependencies]
ui = { path = "assets/ui" }

[dev-dependencies]
outside = { path = "../../../elsewhere" }
"#,
        ),
        (
            root.join("crates/app/assets/ui/Cargo.toml"),
            r#"
[package]
name = "ui"

[dependencies]
widgets = { path = "../../widgets" }
"#,
        ),
        (
            root.join("crates/app/widgets/Cargo.toml"),
            "[package]\nname = \"widgets\"\n",
        ),
    ]);
    let workspace = CargoWorkspace::read_with(root, |path| {
        files
            .get(path)
            .map(|text| (*text).to_owned())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no {}", path.display())))
    })
    .unwrap();

    assert_eq!(
        compiled(&workspace, &["app"], &FeatureSelection::default(), true),
        ["app", "ui", "widgets"]
    );
    assert_eq!(
        compiled(&workspace, &["ui"], &FeatureSelection::default(), false),
        ["ui", "widgets"]
    );
}

#[test]
fn linked_crates_leave_out_build_dependencies_and_withheld_features() {
    let workspace = workspace(&[
        (
            "app",
            r#"
[features]
default = ["audio", "authoring"]
audio = ["dep:audio"]
authoring = ["dep:writer", "core/authoring"]
generate = ["dep:generator"]

[dependencies]
core = { path = "../core" }
audio = { path = "../audio", optional = true }
writer = { path = "../writer", optional = true }

[build-dependencies]
generator = { path = "../generator", optional = true }
"#,
        ),
        (
            "core",
            r#"
[features]
authoring = []
"#,
        ),
        ("audio", ""),
        ("writer", ""),
        ("generator", ""),
    ])
    .unwrap();
    let linked = workspace
        .linked_crates(&["app"], &selection(true, false, &["generate"]), |feature| {
            feature == "authoring"
        })
        .unwrap();

    assert_eq!(
        linked.keys().map(String::as_str).collect::<Vec<_>>(),
        ["app", "audio", "core"],
        "a build dependency and what only a withheld feature turns on stay out"
    );
    assert_eq!(
        linked["app"].iter().map(String::as_str).collect::<Vec<_>>(),
        ["audio", "default", "generate"]
    );
    assert!(linked["core"].is_empty(), "{linked:?}");
}

#[test]
fn each_part_names_what_turned_it_on() {
    let workspace = workspace(&[
        (
            "host",
            r#"
[features]
default = []
sound = ["audio?/wav", "dep:audio"]
quiet = ["audio?/mp3"]

[dependencies]
core = { path = "../core" }
audio = { path = "../audio", optional = true, features = ["mixer"] }
"#,
        ),
        ("core", ""),
        (
            "audio",
            r#"
[features]
default = []
mixer = []
wav = ["codec"]
mp3 = ["codec"]
codec = ["dep:codec"]

[dependencies]
codec = { path = "../codec", optional = true }
"#,
        ),
        ("codec", ""),
    ])
    .unwrap();
    let enabled = workspace
        .linked_by(&["host"], &selection(false, false, &["quiet", "sound"]))
        .unwrap();
    let paths = enabled
        .parts()
        .map(|part| {
            let path = enabled.path(part).iter().map(ToString::to_string).collect::<Vec<_>>();
            path.join(" -> ")
        })
        .collect::<Vec<_>>();

    assert_eq!(
        paths,
        [
            "host/sound -> audio",
            "host/quiet -> audio/mp3 -> audio/codec",
            "host/sound -> audio/default",
            "host/sound -> audio/mixer",
            "host/quiet -> audio/mp3",
            "host/sound -> audio/wav",
            "host/quiet -> audio/mp3 -> audio/codec -> codec",
            "host -> core",
            "host",
            "host/quiet",
            "host/sound",
        ],
        "a weak value that waits keeps the feature that names it as its cause"
    );
    assert!(enabled.has_feature("audio", "codec"));
    assert!(!enabled.has_feature("audio", "sound"));
    assert!(!enabled.has_feature("codec", "default"));
}

#[test]
fn the_live_workspace_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = CargoWorkspace::read(&root).unwrap();

    assert_eq!(
        compiled(
            &workspace,
            &["acacia-engine-packages"],
            &FeatureSelection::default(),
            true
        ),
        ["acacia-engine-packages"]
    );
}
