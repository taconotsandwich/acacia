//! The guard on a small workspace: one package, `fixture`, with a library,
//! the bin `tool`, and the integration tests and build script a case gives
//! as text.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::effects::Reader;
use super::program::Crate;
use super::reach::Analysis;
use super::source::unit_of;
use super::workspace::{Member, Workspace};
use super::*;
use crate::test_support::no_fail_fast;

struct Fixture {
    analysis: Analysis,
    inventory: CargoInventory,
}

/// The library is `lib`, `tool` runs `main`, `tests` are (name, text) and
/// `script` is the build script's text.
fn fixture(lib: &str, main: &str, tests: &[(&str, &str)], script: Option<&str>) -> Fixture {
    let unit = |text: &str| unit_of(text).unwrap();
    let krate = |target: &str, kind: &str, text: &str, library: bool| Crate {
        package: "fixture".to_owned(),
        target: target.to_owned(),
        kind: kind.to_owned(),
        unit: unit(text).into(),
        external_dependencies: BTreeMap::new(),
        deps: if library {
            BTreeMap::new()
        } else {
            BTreeMap::from([("fixture".to_owned(), 0)])
        },
        normal: if library { BTreeSet::new() } else { BTreeSet::from([0]) },
    };
    let mut crates = vec![krate("fixture", "lib", lib, true), krate("tool", "bin", main, false)];
    let mut targets = vec![
        fixture_target("fixture", "lib", InventoryKind::Library),
        fixture_target("tool", "bin", InventoryKind::Binary),
    ];
    for (name, text) in tests {
        crates.push(krate(name, "test", text, false));
        targets.push(fixture_target(name, "test", InventoryKind::IntegrationTest));
    }
    let members = BTreeMap::from([(
        "fixture".to_owned(),
        Member {
            manifest: "fixture/Cargo.toml".to_owned(),
            bins: vec!["tool".to_owned()],
            default_run: None,
            build_script: script.is_some_and(|text| unit(text).feature_neutral_build_script != Some(true)),
            feature_absence: true,
        },
    )]);
    let scripts = script
        .map(|text| ("build.rs".to_owned(), unit(text).into()))
        .into_iter()
        .collect::<Vec<_>>();
    Fixture {
        analysis: Analysis::new(Workspace::new(crates, members, &scripts).unwrap()),
        inventory: fixture_inventory(targets),
    }
}

/// A step that runs `command` on `host`, or anywhere, each of its targets
/// whichever fails.
fn step(id: &str, host: Option<&str>, command: &[&str]) -> CatalogStep {
    let mut step = catalog_step(id, None, &no_fail_fast(command));
    step.host = host.unwrap_or("any").to_owned();
    step
}

impl Fixture {
    fn reader(&self) -> Reader<'_> {
        Reader {
            root: Path::new("/nonexistent"),
            inventory: &self.inventory,
            dump: None,
            analysis: &self.analysis,
        }
    }

    fn effects(&self, steps: &[CatalogStep]) -> Vec<Effects> {
        let reader = self.reader();
        let effects = steps.iter().map(|step| reader.step(step)).collect::<Vec<_>>();
        for effects in &effects {
            assert!(effects.errors.is_empty(), "{:?}", effects.errors);
        }
        effects
    }

    fn findings(&self, steps: &[CatalogStep], runner: bool) -> Vec<String> {
        findings(steps, &self.effects(steps), runner)
    }
}

const LINUX: Option<&str> = Some("linux-x86_64");
const MACOS: Option<&str> = Some("macos-aarch64");

/// A test that starts `tool` by a path under the target folder, and one
/// that starts it beside the test's own executable.
const BY_PATH: &str = r#"
#[test]
fn starts_the_tool() {
    std::process::Command::new("target/debug/tool").status().unwrap();
}
"#;
const BESIDE: &str = r#"
#[test]
fn starts_the_tool_beside_deps() {
    let test = std::env::current_exe().unwrap();
    let deps = test.parent().unwrap();
    assert!(deps.ends_with("deps"));
    std::process::Command::new(deps.parent().unwrap().join("tool")).status().unwrap();
}
"#;

#[test]
fn a_test_that_starts_a_bin_by_any_path_runs_it() {
    let fixture = fixture("", "fn main() {}", &[("by_path", BY_PATH), ("beside", BESIDE)], None);
    let steps = [
        step("path", LINUX, &["cargo", "test", "-p", "fixture", "--test", "by_path"]),
        step("beside", LINUX, &["cargo", "test", "-p", "fixture", "--test", "beside"]),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(
        fixture.findings(&steps, true),
        [
            "beside and build: target/debug/tool",
            "path and build: target/debug/tool",
        ]
    );
}

/// A helper that finds the running executable runs a bin only for the
/// caller that names it: a test that reaches the helper through another
/// caller runs nothing beside itself.
#[test]
fn a_bin_named_by_a_caller_runs_only_through_that_caller() {
    let lib = r#"
pub fn bin_dir() -> std::path::PathBuf {
    let test = std::env::current_exe().unwrap();
    let deps = test.parent().unwrap();
    assert!(deps.ends_with("deps"));
    deps.parent().unwrap().to_path_buf()
}
pub fn tool() -> std::path::PathBuf {
    bin_dir().join("tool")
}
"#;
    let tests = [
        (
            "runs",
            "#[test]\nfn runs() { std::process::Command::new(fixture::tool()).status().unwrap(); }\n",
        ),
        (
            "looks",
            "#[test]\nfn looks() { assert!(fixture::bin_dir().is_dir()); }\n",
        ),
    ];
    let fixture = fixture(lib, "fn main() {}", &tests, None);
    let test = |id| step(id, LINUX, &["cargo", "test", "-p", "fixture", "--test", id]);
    let steps = [
        test("runs"),
        test("looks"),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["runs and build: target/debug/tool"]);
}

/// A variant a `match` maps to a bin's name names that bin: a caller that
/// hands the layout beside the running executable the variant for `tool`
/// runs it, and one that hands it another variant runs nothing, however
/// deep the lookup of the name sits.
#[test]
fn a_variant_a_match_maps_to_a_bin_name_runs_that_bin() {
    let lib = r#"
pub enum Tool {
    Main,
    Other,
}
impl Tool {
    fn base_name(self) -> &'static str {
        match self {
            Tool::Main => "tool",
            Tool::Other => "other",
        }
    }
    fn file_name(self) -> String {
        format!("{}{}", self.base_name(), std::env::consts::EXE_SUFFIX)
    }
}
pub struct Layout(std::path::PathBuf);
impl Layout {
    pub fn current() -> Layout {
        let test = std::env::current_exe().unwrap();
        let deps = test.parent().unwrap();
        assert!(deps.ends_with("deps"));
        Layout(deps.parent().unwrap().to_path_buf())
    }
    pub fn tool(&self, tool: Tool) -> std::path::PathBuf {
        self.0.join(tool.file_name())
    }
}
"#;
    let starts = |variant: &str| {
        format!(
            "#[test]\nfn starts() {{\n    let tool = fixture::Layout::current().tool(fixture::Tool::{variant});\n    \
             std::process::Command::new(tool).status().unwrap();\n}}\n"
        )
    };
    let (main, other) = (starts("Main"), starts("Other"));
    // A tool's folder names no bin: what runs there is the file it joins.
    let folder = "#[test]\nfn starts() {\n    let tool = fixture::Layout::current();\n    \
                  let folder = tool.tool(fixture::Tool::Main).parent().unwrap().to_owned();\n    \
                  std::process::Command::new(folder.join(\"helper\")).status().unwrap();\n}\n";
    let fixture = fixture(
        lib,
        "fn main() {}",
        &[("main", &main), ("other", &other), ("folder", folder)],
        None,
    );
    let test = |id| step(id, LINUX, &["cargo", "test", "-p", "fixture", "--test", id]);
    let steps = [
        test("main"),
        test("other"),
        test("folder"),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["main and build: target/debug/tool"]);
}

/// A struct literal's `..Default::default()` builds that struct, so it calls
/// that type's `default` and not that of another type the run holds.
#[test]
fn a_default_struct_base_calls_only_the_structs_own_default() {
    let lib = r#"
pub struct Loud;
impl Default for Loud {
    fn default() -> Self {
        std::process::Command::new("target/debug/tool").status().unwrap();
        Loud
    }
}
pub struct Options {
    pub verbose: bool,
    pub loud: Option<Loud>,
}
impl Default for Options {
    fn default() -> Self {
        Options { verbose: false, loud: None }
    }
}
pub fn options() -> Options {
    Options { verbose: true, ..Default::default() }
}
pub fn loud() -> Loud {
    Loud { ..Default::default() }
}
"#;
    let tests = [
        ("options", "#[test]\nfn options() { fixture::options(); }\n"),
        ("loud", "#[test]\nfn loud() { fixture::loud(); }\n"),
    ];
    let fixture = fixture(lib, "fn main() {}", &tests, None);
    let test = |id| step(id, LINUX, &["cargo", "test", "-p", "fixture", "--test", id]);
    let steps = [
        test("options"),
        test("loud"),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["loud and build: target/debug/tool"]);
}

#[test]
fn a_path_runs_a_bin_where_a_process_starts_or_a_variable_names_it() {
    let lib = r#"
pub const TOOL: &str = "target/debug/tool";
pub fn tool() -> &'static str {
    TOOL
}
pub struct Runner;
impl Runner {
    pub fn go(&self) {
        std::process::Command::new("runner").status().unwrap();
    }
}
pub struct Plan;
impl Plan {
    pub fn go(&self) {}
}
"#;
    let tests = [
        (
            "data",
            "#[test]\nfn data() { assert!(fixture::TOOL.ends_with(\"tool\")); }\n",
        ),
        (
            "planned",
            "#[test]\nfn planned() { fixture::Plan.go(); assert!(!fixture::TOOL.is_empty()); }\n",
        ),
        (
            "starts",
            "#[test]\nfn starts() { std::process::Command::new(fixture::tool()).status().unwrap(); }\n",
        ),
    ];
    let fixture = fixture(lib, "fn main() {}", &tests, None);
    let test = |id, test, variable: Option<&'static str>| {
        let mut command = variable.map_or_else(Vec::new, |variable| vec!["env", variable]);
        command.extend(["cargo", "test", "-p", "fixture", "--test", test]);
        step(id, LINUX, &command)
    };
    let steps = [
        test("data", "data", None),
        test("planned", "planned", None),
        test("starts", "starts", None),
        test("variable", "data", Some("TOOL=target/debug/tool")),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(
        fixture.findings(&steps, true),
        [
            "starts and build: target/debug/tool",
            "variable and build: target/debug/tool",
        ]
    );
}

#[test]
fn a_method_call_reaches_only_the_types_the_run_makes() {
    let lib = r#"
pub struct Starter;
impl Starter {
    pub fn go(&self) {
        std::process::Command::new("target/debug/tool").status().unwrap();
    }
}
pub struct Idle;
impl Idle {
    pub fn go(&self) {}
}
pub fn idle() -> Idle {
    Idle
}
pub fn starter() -> Starter {
    Starter
}
"#;
    let tests = [
        ("idle", "#[test]\nfn idle() { fixture::idle().go(); }\n"),
        ("starts", "#[test]\nfn starts() { fixture::starter().go(); }\n"),
    ];
    let fixture = fixture(lib, "fn main() {}", &tests, None);
    let test = |id| step(id, LINUX, &["cargo", "test", "-p", "fixture", "--test", id]);
    let steps = [
        test("idle"),
        test("starts"),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["starts and build: target/debug/tool"]);
}

#[test]
fn a_filter_that_skips_every_test_starting_a_bin_runs_none() {
    let mixed = format!("{BY_PATH}\n#[test]\nfn other() {{}}\n");
    let fixture = fixture("", "fn main() {}", &[("mixed", &mixed)], None);
    let test = |id, filter: &[&str]| {
        let mut command = vec!["cargo", "test", "-p", "fixture", "--test", "mixed", "--"];
        command.extend(filter);
        step(id, LINUX, &command)
    };
    let steps = [
        test("other", &["other"]),
        test("skips", &["--skip", "starts"]),
        test("exact", &["--exact", "starts_the_tool"]),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["exact and build: target/debug/tool"]);
}

#[test]
fn cargo_run_runs_the_bin_it_builds() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let steps = [
        step("run", LINUX, &["cargo", "run", "-p", "fixture"]),
        step("same", LINUX, &["cargo", "build", "-p", "fixture"]),
        step(
            "other",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
    ];
    assert_eq!(fixture.findings(&steps, true), ["run and other: target/debug/tool"]);
}

#[test]
fn a_cargo_call_inside_a_test_or_a_bin_rebuilds_bins() {
    let lib = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn builds_the_tool() {
        std::process::Command::new(env!("CARGO"))
            .args(["build", "-p", "fixture"])
            .status()
            .unwrap();
    }
}
"#;
    let main = r#"
fn main() {
    std::process::Command::new("cargo")
        .args(["build", "-p", "fixture", "--release"])
        .status()
        .unwrap();
}
"#;
    let fixture = fixture(lib, main, &[], None);
    let steps = [
        step("unit", LINUX, &["cargo", "test", "-p", "fixture", "--lib"]),
        step("debug", LINUX, &["target/debug/tool"]),
        step("release", LINUX, &["target/release/tool"]),
    ];
    assert_eq!(
        fixture.findings(&steps, true),
        [
            "debug and unit: target/debug/tool",
            "release and debug: target/release/tool",
        ]
    );
}

#[test]
fn a_cargo_call_that_names_another_manifest_builds_none_of_ours() {
    let lib = r#"
pub fn build_other(root: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO"));
    command.args(["build", "--manifest-path"]).arg(root.join("other/Cargo.toml"));
    command
}
#[cfg(test)]
mod tests {
    #[test]
    fn builds_the_other_project() {
        let (manifest, dependency) = ("Cargo.toml", "fixture");
        assert!(manifest.len() > dependency.len());
        super::build_other(std::path::Path::new(".")).status().unwrap();
    }
}
"#;
    let ours = r#"
#[test]
fn builds_ours() {
    std::process::Command::new(env!("CARGO"))
        .args(["build", "-p", "fixture"])
        .status()
        .unwrap();
}
"#;
    let fixture = fixture(lib, "fn main() {}", &[("ours", ours)], None);
    let steps = [
        step("run", LINUX, &["cargo", "run", "-p", "fixture"]),
        step("unit", LINUX, &["cargo", "test", "-p", "fixture", "--lib"]),
        step("ours", LINUX, &["cargo", "test", "-p", "fixture", "--test", "ours"]),
    ];
    assert_eq!(fixture.findings(&steps, true), ["run and ours: target/debug/tool"]);
}

#[test]
fn a_library_build_of_another_workspace_leaves_no_bin() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let library = ["cargo", "build", "--manifest-path", "other/Cargo.toml", "--lib"];
    let effects = fixture.effects(&[step("library", LINUX, &library)]);
    assert!(effects[0].writes.is_empty());
}

#[test]
fn a_bin_build_of_another_workspace_is_unread() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let bin = ["cargo", "build", "--manifest-path", "other/Cargo.toml", "--bin", "tool"];
    let effects = fixture.reader().step(&step("bin", LINUX, &bin));
    assert!(effects.writes.is_empty());
    assert_eq!(
        effects.errors,
        ["`cargo build --manifest-path other/Cargo.toml --bin tool`: no workspace package at `other/Cargo.toml`"]
    );
}

#[test]
fn a_variable_that_changes_the_build_makes_another_bin() {
    let main = r#"fn main() { println!("{} {}", env!("FIXTURE_FLAVOR"), env!("CARGO_PKG_NAME")); }"#;
    let script = r#"fn main() { println!("cargo::rerun-if-env-changed=FIXTURE_SCRIPT"); }"#;
    let fixture = fixture("", main, &[], Some(script));
    let build = |id, variable| step(id, LINUX, &["env", variable, "cargo", "build", "-p", "fixture"]);
    let steps = [
        step("run", LINUX, &["cargo", "run", "-p", "fixture"]),
        build("color", "CARGO_TERM_COLOR=always"),
        build("jobs", "CARGO_BUILD_JOBS=2"),
        build("package", "CARGO_PKG_NAME=other"),
        build("flags", "RUSTFLAGS=-Cdebuginfo=0"),
        build("profile", "CARGO_PROFILE_DEV_OPT_LEVEL=1"),
        build("read", "FIXTURE_FLAVOR=other"),
        build("watched", "FIXTURE_SCRIPT=other"),
    ];
    assert_eq!(
        fixture.findings(&steps, true),
        [
            "run and flags: target/debug/tool",
            "run and profile: target/debug/tool",
            "run and read: target/debug/tool",
            "run and watched: target/debug/tool",
        ]
    );
}

#[test]
fn a_probe_builds_without_the_steps_environment() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let probe = json!({ "recipes": { "tool": recipe(json!([]), &["just --dump", "just --justfile ci/mod.just --dump --dump-format json", "cargo run -p fixture"]) }, "modules": {} });
    let dump = serde_json::from_value::<crate::step_catalog::dump::Dump>(
        json!({ "modules": { "probe": probe }, "recipes": {} }),
    )
    .unwrap();
    let mut probed = step("probed", LINUX, &["true"]);
    probed.probes = vec!["tool".to_owned()];
    probed.env.insert(
        "CARGO_INCREMENTAL".to_owned(),
        crate::step_catalog::EnvValue::Literal("0".to_owned()),
    );
    let steps = [step("run", LINUX, &["cargo", "run", "-p", "fixture"]), probed];
    let reader = Reader {
        dump: Some(&dump),
        ..fixture.reader()
    };
    let effects = steps.iter().map(|step| reader.step(step)).collect::<Vec<_>>();
    assert!(effects[1].errors.is_empty(), "{:?}", effects[1].errors);
    assert!(!effects[1].uses.is_empty(), "the probe runs the tool");
    assert_eq!(findings(&steps, &effects, true), Vec::<String>::new());
    for words in [
        &["--not-a-just-action"][..],
        &["missing"][..],
        &["--dump", "probe::tool"][..],
        &["--dump", "--dump-format", "unknown"][..],
        &["--dump", "--dump-format", "json", "probe::tool"][..],
    ] {
        assert!(super::just::commands(&dump, &owned(words), &BTreeMap::new()).is_err());
    }
}

#[test]
fn a_step_that_builds_a_bin_two_ways_may_run_either() {
    let fixture = fixture("", "fn main() {}", &[("idle", "#[test]\nfn idle() {}\n")], None);
    let gated = ["cargo", "test", "-p", "fixture", "--features", "gated"];
    let mut both = step("both", LINUX, &gated);
    both.lines.push(owned(&["cargo", "run", "-p", "fixture"]));
    let steps = [both, step("test", LINUX, &gated)];
    assert_eq!(fixture.findings(&steps, true), ["both and test: target/debug/tool"]);
}

#[test]
fn cargo_test_builds_bins_with_its_dev_dependencies_features() {
    let fixture = fixture("", "fn main() {}", &[("idle", "#[test]\nfn idle() {}\n")], None);
    let steps = [
        step("run", LINUX, &["cargo", "run", "-p", "fixture"]),
        step("test", LINUX, &["cargo", "test", "-p", "fixture"]),
    ];
    assert_eq!(fixture.findings(&steps, true), ["run and test: target/debug/tool"]);
}

#[test]
fn on_macos_only_the_runner_keeps_an_identical_build_from_cargo_run() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let steps = [
        step("run", MACOS, &["cargo", "run", "-p", "fixture"]),
        step("same", MACOS, &["cargo", "build", "-p", "fixture"]),
    ];
    assert_eq!(fixture.findings(&steps, false), ["run and same: target/debug/tool"]);
    assert!(fixture.findings(&steps, true).is_empty());
}

#[test]
fn a_bin_lane_is_checked_both_ways() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let mut steps = vec![
        step("run", LINUX, &["cargo", "run", "-p", "fixture"]),
        step(
            "build",
            LINUX,
            &["cargo", "build", "-p", "fixture", "--features", "gated"],
        ),
        step("check", LINUX, &["cargo", "check", "-p", "fixture"]),
    ];
    for step in &mut steps {
        step.resources.push("tool-bin".to_owned());
    }
    let effects = fixture.effects(&steps);
    let lanes = BTreeSet::from(["tool-bin"]);
    assert!(findings(&steps, &effects, true).is_empty());
    assert_eq!(idle(&steps, &effects, true, &lanes), ["check: tool-bin"]);
}

#[test]
fn a_script_runs_the_commands_its_shell_would() {
    let run = |text: &str, args: &[&str]| {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        super::shell::commands(text, &args, &BTreeMap::new())
            .unwrap()
            .into_iter()
            .map(|command| command.words.join(" "))
            .collect::<Vec<_>>()
    };
    // A pipe ends the command before it.
    assert_eq!(run("one x | two y\n", &[]), ["one x", "two y"]);
    // An `exec` that always runs ends the script; one that may not does not.
    let dispatch = "case $1 in a) exec one ;; esac\ntwo\n";
    assert_eq!(run(dispatch, &["a"]), ["one"]);
    assert_eq!(run(dispatch, &["b"]), ["two"]);
    assert_eq!(
        run("test -x one && exec one\nif x; then exec two; fi\nthree\n", &[]),
        ["test -x one", "one", "x", "two", "three"]
    );
    // A substitution's commands run, and its value is not known.
    assert_eq!(
        run("case $(uname -s) in Darwin) one ;; *) two ;; esac\n", &[]),
        ["uname -s", "one", "two"]
    );
    // A function's body runs at each call, with the call's arguments.
    assert_eq!(
        run(
            "build() {\n    local package=$1\n    cargo build -p \"$package\"\n}\nbuild a\nbuild b\n",
            &[]
        ),
        ["cargo build -p a", "cargo build -p b"]
    );
}

#[path = "argv_sites.rs"]
mod argv_sites;

#[path = "coverage_targets.rs"]
mod coverage_targets;

#[path = "test_context.rs"]
mod test_context;

#[path = "directory_data.rs"]
mod directory_data;

#[path = "process_actions.rs"]
mod process_actions;

#[path = "method_arguments.rs"]
mod method_arguments;

#[path = "feature_context.rs"]
mod feature_context;

#[path = "copies.rs"]
mod copies;
