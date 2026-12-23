use super::managed::build_managed_engine_dll;
use super::*;
use crate::build::dotnet_output::DotnetOutput;
use acacia_scripting_build::EngineBuildSettings;

/// A C# type only the named package, or the editor build, compiles into
/// `Acacia.Engine`.
struct PackageType {
    package: &'static str,
    name: &'static str,
}

/// Compiled in by `AcaciaEditor=true` alone.
const EDITOR_ONLY_TYPE: &str = "ReloadBridge";

const TWEENING: PackageType = PackageType {
    package: "acacia-tweening",
    name: "TweenClip",
};
const AUDIO: PackageType = PackageType {
    package: "acacia-audio",
    name: "AudioBarEvent",
};

struct Built {
    defines: String,
    editor: bool,
    engine_dll: PathBuf,
    intermediate_bytes: Option<Vec<u8>>,
}

impl Built {
    fn settings(&self) -> EngineBuildSettings<'_> {
        EngineBuildSettings {
            package_defines: &self.defines,
            editor: self.editor,
            browser: false,
            native_aot: false,
        }
    }

    fn engine_obj(&self) -> PathBuf {
        self.settings()
            .output_root(&acacia_paths::engine_output_root(&acacia_paths::engine_source_root()).unwrap())
            .join("obj/Acacia.Engine")
    }

    /// The `obj` of `Acacia.Analyzers`, which every `Acacia.Engine` build
    /// references: one per output root, so concurrent roots never restore or
    /// compile into the same folder.
    fn analyzers_obj(&self) -> PathBuf {
        self.settings()
            .output_root(&acacia_paths::engine_output_root(&acacia_paths::engine_source_root()).unwrap())
            .join("obj/Acacia.Analyzers")
    }

    fn intermediate_dll(&self) -> PathBuf {
        self.engine_obj().join("Debug/net10.0/Acacia.Engine.dll")
    }

    fn assemblies(&self) -> [(&'static str, Vec<u8>); 2] {
        assert!(
            self.engine_dll.is_file(),
            "no output assembly at {}",
            self.engine_dll.display()
        );
        let output_bytes = std::fs::read(&self.engine_dll).unwrap();
        let intermediate = self.intermediate_dll();
        let intermediate_bytes = self
            .intermediate_bytes
            .clone()
            .unwrap_or_else(|| panic!("no intermediate assembly at {}", intermediate.display()));
        [("output", output_bytes), ("intermediate", intermediate_bytes)]
    }
}

fn project(packages: &[&str]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let list = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        directory.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"engine-output\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{list}]\n"
        ),
    )
    .unwrap();
    directory
}

/// Build the engine for a project's packages, from an `obj` folder no earlier
/// build wrote, holding the root's lock across the clean, the build, and the
/// intermediate-assembly read.
fn build_engine(project_dir: &Path, editor: bool) -> Result<Built, BuildError> {
    let mut ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )?;
    step_resolve_packages(&mut ctx)?;
    let defines = managed_build_defines(Some(&ctx.runtime_packages), ctx.role.is_server());
    let mut built = Built {
        defines,
        editor,
        engine_dll: PathBuf::new(),
        intermediate_bytes: None,
    };
    let dotnet_output = DotnetOutput::acquire(&ctx, &built.settings())?;
    std::fs::remove_dir_all(built.engine_obj()).or_else(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })?;
    built.engine_dll = build_managed_engine_dll(&ctx, "Debug", &dotnet_output)?;
    let intermediate = built.intermediate_dll();
    built.intermediate_bytes = intermediate
        .is_file()
        .then(|| std::fs::read(&intermediate))
        .transpose()?;
    drop(dotnet_output);
    Ok(built)
}

fn bytes_contain(bytes: &[u8], name: &str) -> bool {
    let name = name.as_bytes();
    bytes.windows(name.len()).any(|window| window == name)
}

fn assert_built_with_own_defines(built: &Built, has: &PackageType, lacks: &PackageType) {
    for (what, bytes) in built.assemblies() {
        assert!(
            bytes_contain(&bytes, has.name),
            "the {what} assembly of `{}` lacks {}",
            has.package,
            has.name
        );
        assert!(
            !bytes_contain(&bytes, lacks.name),
            "the {what} assembly of `{}` has {} of `{}`",
            has.package,
            lacks.name,
            lacks.package
        );
    }
}

#[test]
fn parallel_engine_builds_of_different_packages_each_keep_their_own_defines() {
    let tweening = project(&[TWEENING.package]);
    let audio = project(&[AUDIO.package]);

    let (tweening_built, audio_built) = std::thread::scope(|scope| {
        let tweening = scope.spawn(|| build_engine(tweening.path(), false));
        let audio = scope.spawn(|| build_engine(audio.path(), false));
        (tweening.join().unwrap(), audio.join().unwrap())
    });

    let tweening_built = tweening_built.unwrap();
    let audio_built = audio_built.unwrap();
    assert_ne!(tweening_built.defines, audio_built.defines);
    assert_built_with_own_defines(&tweening_built, &TWEENING, &AUDIO);
    assert_built_with_own_defines(&audio_built, &AUDIO, &TWEENING);
}

#[test]
fn parallel_editor_and_player_engine_builds_of_one_selection_stay_apart() {
    let player_project = project(&[TWEENING.package, AUDIO.package]);
    let editor_project = project(&[TWEENING.package, AUDIO.package]);

    let (player, editor) = std::thread::scope(|scope| {
        let player = scope.spawn(|| build_engine(player_project.path(), false));
        let editor = scope.spawn(|| build_engine(editor_project.path(), true));
        (player.join().unwrap(), editor.join().unwrap())
    });

    let player = player.unwrap();
    let editor = editor.unwrap();
    assert_eq!(player.defines, editor.defines);
    assert_ne!(player.engine_obj(), editor.engine_obj());
    assert_ne!(player.analyzers_obj(), editor.analyzers_obj());
    for built in [&player, &editor] {
        assert!(
            built.analyzers_obj().join("project.assets.json").is_file(),
            "the {} build did not restore Acacia.Analyzers under its own root",
            if built.editor { "editor" } else { "player" }
        );
    }
    for (built, has_editor_type) in [(&player, false), (&editor, true)] {
        for (what, bytes) in built.assemblies() {
            assert_eq!(
                bytes_contain(&bytes, EDITOR_ONLY_TYPE),
                has_editor_type,
                "the {what} assembly of the {} build",
                if built.editor { "editor" } else { "player" }
            );
        }
    }
}
