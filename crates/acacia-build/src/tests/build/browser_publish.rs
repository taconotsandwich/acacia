use std::time::Duration;

use acacia_asset::RuntimeRole;

use super::*;
use crate::platform::{BuildProfile, TargetPlatform};

struct Project {
    directory: tempfile::TempDir,
    context: BuildContext,
}

impl Project {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        for (path, content) in [
            (
                "acacia.toml",
                "[project]\nname = \"web-game\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
            ),
            ("engine/Acacia.Engine.dll", "engine"),
            ("bridge/acacia_web_bridge.o", "bridge-obj"),
            ("bridge/acacia_web_bridge.lib.js", "bridge-lib-js"),
            ("assets/hero.acaciadata", "hero"),
            ("assets/hero.png", "hero"),
            ("assets/scripts/csharp/Game.csproj", "<Project />"),
            ("assets/scripts/csharp/Hero.cs", "class Hero;"),
            ("assets/scripts/csharp/libs/Physics.dll", "physics"),
            ("assets/scripts/csharp/Lib/obj/Lib.csproj.nuget.g.props", "<Project />"),
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        let context =
            BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Web, RuntimeRole::Client, None).unwrap();
        std::fs::create_dir_all(context.paths.msbuild_dir()).unwrap();
        Self { directory, context }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.directory.path().join(relative)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn remove(&self, relative: &str) {
        std::fs::remove_file(self.path(relative)).unwrap();
    }

    fn capture_with(&self, dotnet_sdk: &str, arguments: &[&str]) -> BrowserPublishReceipt {
        let arguments = arguments
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect::<Vec<_>>();
        let engine = self.path("engine/Acacia.Engine.dll");
        let bridge_obj = self.path("bridge/acacia_web_bridge.o");
        let bridge_js_lib = self.path("bridge/acacia_web_bridge.lib.js");
        BrowserPublishReceipt::capture(
            &self.context,
            dotnet_sdk,
            &arguments,
            &[&engine, &bridge_obj, &bridge_js_lib],
        )
        .unwrap()
    }

    fn capture(&self) -> BrowserPublishReceipt {
        self.capture_with("10.0.405", &["-c", "Debug"])
    }

    fn receipt_path(&self) -> PathBuf {
        self.context.paths.msbuild_dir().join("browser-publish.toml")
    }

    /// Sets the modification time of every file, then of the ones in `later`.
    fn set_modified(&self, time: SystemTime, later: &[(&str, SystemTime)]) {
        let all = walk_files(self.directory.path(), WalkOptions::default()).unwrap();
        let all = all.into_iter().map(|path| (path, time));
        let later = later.iter().map(|(path, time)| (self.path(path), *time));
        for (path, time) in all.chain(later) {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        }
    }
}

#[test]
fn an_input_msbuild_does_not_compare_changes_the_receipt() {
    let project = Project::new();
    let base = project.capture();
    assert_eq!(project.capture(), base);
    assert_ne!(project.capture_with("10.0.404", &["-c", "Debug"]), base);
    assert_ne!(project.capture_with("10.0.405", &["-c", "Release"]), base);

    type Change = fn(&Project);
    let changes: [(&str, Change); 16] = [
        ("engine", |project| project.write("engine/Acacia.Engine.dll", "other")),
        ("bridge object", |project| {
            project.write("bridge/acacia_web_bridge.o", "other-obj")
        }),
        ("bridge js library", |project| {
            project.write("bridge/acacia_web_bridge.lib.js", "other-lib-js")
        }),
        ("project", |project| {
            project.write("assets/scripts/csharp/Game.csproj", "<Project></Project>")
        }),
        ("renamed project", |project| {
            let scripts = project.path("assets/scripts/csharp");
            std::fs::rename(scripts.join("Game.csproj"), scripts.join("Main.csproj")).unwrap();
        }),
        ("library", |project| {
            project.write("assets/scripts/csharp/libs/Physics.dll", "other")
        }),
        ("removed library", |project| {
            project.remove("assets/scripts/csharp/libs/Physics.dll")
        }),
        ("properties", |project| {
            project.write("assets/scripts/csharp/Lib/Shared.PROPS", "")
        }),
        ("targets", |project| {
            project.write("assets/scripts/csharp/Shared.targets", "")
        }),
        ("response file", |project| {
            project.write("assets/scripts/csharp/Game.rsp", "")
        }),
        ("user file", |project| {
            project.write("assets/scripts/csharp/Game.csproj.user", "")
        }),
        ("analyzer settings", |project| {
            project.write("assets/scripts/csharp/.editorconfig", "")
        }),
        ("inherited properties", |project| {
            project.write("Directory.Build.props", "")
        }),
        ("asset data file", |project| {
            project.write("assets/villain.acaciadata", "")
        }),
        ("binding data file", |project| {
            project.write("caches/bindings/morphs/face.acaciadata", "")
        }),
        ("settings data file", |project| {
            project.write("settings/project/input.acaciadata", "")
        }),
    ];
    for (name, change) in changes {
        let project = Project::new();
        let before = project.capture();
        change(&project);
        assert_ne!(project.capture(), before, "{name}");
    }

    let project = Project::new();
    let before = project.capture();
    project.remove("assets/hero.acaciadata");
    assert_ne!(project.capture(), before, "removed data file");
}

#[test]
fn an_input_msbuild_compares_or_never_reads_keeps_the_receipt() {
    let project = Project::new();
    let base = project.capture();
    project.write("assets/scripts/csharp/Hero.cs", "class Hero { }");
    project.write("assets/scripts/csharp/Villain.cs", "class Villain;");
    project.write("assets/hero.acaciadata", "other");
    project.write("assets/hero.png", "other");
    project.write("assets/villain.png", "villain");
    project.write("assets/scripts/csharp/Lib/obj/Lib.csproj.nuget.g.props", "other");
    project.write("assets/scripts/csharp/Lib/bin/Lib.dll", "lib");
    project.write("Game.props", "");
    std::fs::create_dir(project.path("Directory.Build.targets")).unwrap();
    assert_eq!(project.capture(), base);
}

#[test]
fn only_a_recorded_publish_with_the_same_inputs_matches() {
    let project = Project::new();
    let cache_dir = project.context.paths.msbuild_dir();
    let receipt = project.capture();
    assert!(!receipt.matches_last_publish(&cache_dir));

    receipt
        .record(&project.context, SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    assert!(receipt.matches_last_publish(&cache_dir));
    assert!(
        !project
            .capture_with("10.0.404", &["-c", "Debug"])
            .matches_last_publish(&cache_dir)
    );

    let recorded = std::fs::read_to_string(project.receipt_path()).unwrap();
    for (name, unusable) in [
        ("torn", recorded[..recorded.len() / 2].to_owned()),
        ("other version", recorded.replacen("version = 0", "version = 1", 1)),
        ("unknown field", format!("unknown = 1\n{recorded}")),
    ] {
        assert_ne!(unusable, recorded, "{name}");
        std::fs::write(project.receipt_path(), unusable).unwrap();
        assert!(!receipt.matches_last_publish(&cache_dir), "{name}");
    }

    std::fs::write(project.receipt_path(), recorded).unwrap();
    assert!(receipt.matches_last_publish(&cache_dir));
}

#[test]
fn a_source_saved_during_the_publish_leaves_no_receipt() {
    let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let before = started - Duration::from_secs(1);
    let after = started + Duration::from_secs(1);
    for (path, time, recorded) in [
        ("assets/scripts/csharp/Hero.cs", before, true),
        ("assets/scripts/csharp/Hero.cs", started, false),
        ("assets/scripts/csharp/Hero.cs", after, false),
        ("assets/hero.acaciadata", after, false),
        ("assets/hero.png", after, true),
        ("assets/scripts/csharp/Lib/obj/Lib.AssemblyInfo.cs", after, true),
    ] {
        let project = Project::new();
        project.write("assets/scripts/csharp/Lib/obj/Lib.AssemblyInfo.cs", "");
        project.set_modified(before, &[(path, time)]);
        project.capture().record(&project.context, started).unwrap();
        assert_eq!(project.receipt_path().is_file(), recorded, "{path} at {time:?}");
    }
}

#[test]
fn removing_the_receipt_accepts_only_a_missing_one() {
    let project = Project::new();
    let cache_dir = project.context.paths.msbuild_dir();
    remove_browser_publish_receipt(&cache_dir).unwrap();
    std::fs::write(project.receipt_path(), "").unwrap();
    remove_browser_publish_receipt(&cache_dir).unwrap();
    assert!(!project.receipt_path().exists());
    std::fs::create_dir(project.receipt_path()).unwrap();
    assert!(matches!(
        remove_browser_publish_receipt(&cache_dir),
        Err(BuildError::IO(_))
    ));
}
