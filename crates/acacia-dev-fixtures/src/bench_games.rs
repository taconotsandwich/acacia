//! Shared benchmark worlds (`2d.empty`, `2d.sprites-1000`, `3d.empty`,
//! `3d.meshes-1000`) and release export helpers used by `web-frame` and
//! `mobile-frame`.

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use acacia_asset::ProjectImportStore;
use acacia_build::{BuildProfile, TargetPlatform, bundle};
use acacia_dev_support::cargo_target::cargo_target_dir;
use acacia_project::manifest::ProjectManifest;

use crate::bench_project::copy_clean_project_tree;

const COLUMNS: u32 = 40;
const ROWS: u32 = 25;
const WORLD: &str = "assets/worlds/main.acacia";
const SPRITE_IMAGE: &str = "crates/acacia-build/src/tests/build/fixtures/compression.png";
const MOBILE_ASSEMBLY_TIMEOUT: Duration = Duration::from_secs(600);
const SPRITE_ATLAS: &str = "\
[atlas]

[[atlas.sources]]
path = \"sprite.png\"
";
const CUBE_MATERIAL: &str = "\
type = \"acacia.material.pbrmaterial\"
base_color = [0.9, 0.35, 0.24, 1.0]
metallic = 0.0
roughness = 0.8
emissive_color = [0.0, 0.0, 0.0]
emissive_strength = 0.0
alpha_mode = \"opaque\"
";
const CUBE: &str = "\
o Cube
v -0.5 -0.5 -0.5
v 0.5 -0.5 -0.5
v 0.5 0.5 -0.5
v -0.5 0.5 -0.5
v -0.5 -0.5 0.5
v 0.5 -0.5 0.5
v 0.5 0.5 0.5
v -0.5 0.5 0.5
f 1 4 3 2
f 5 6 7 8
f 1 2 6 5
f 4 8 7 3
f 1 5 8 4
f 2 3 7 6
";

#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub sample: &'static str,
    pub objects: Option<Objects>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Objects {
    Sprites,
    Meshes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedMobileApp {
    pub app_name: String,
    pub identifier: String,
    pub artifact_rel: String,
}

impl Objects {
    /// The components of every object. A sprite lies in its atlas, and the
    /// first mesh of a model is registered as the model itself.
    fn components(self, imports: &ProjectImportStore) -> Result<String, String> {
        let entries = imports.registry().all_entries();
        let id = |path: &str| {
            entries
                .iter()
                .find(|entry| entry.path() == path)
                .map(|entry| entry.id())
                .ok_or_else(|| {
                    let paths: Vec<&str> = entries.iter().map(|entry| entry.path()).collect();
                    format!("the import registered no {path}, only {paths:?}")
                })
        };
        Ok(match self {
            Self::Sprites => format!(
                "[node.components.SpriteRenderer]\nSprite = \"{}\"\n",
                id("assets/sprites.spriteatlas#sprite/sprite.acaciadata")?,
            ),
            Self::Meshes => format!(
                "[node.components.MeshFilter]\nMesh = \"{}\"\n\n[node.components.MeshRenderer]\nMaterial = \"{}\"\n",
                id("assets/cube.obj")?,
                id("assets/cube.acaciadata")?,
            ),
        })
    }

    /// The nodes of a world that holds the objects, each with `components`.
    pub fn nodes(self, components: &str) -> String {
        let mut nodes = String::new();
        for index in 0..COLUMNS * ROWS {
            let column = (index % COLUMNS) as f32 - (COLUMNS - 1) as f32 / 2.0;
            let row = (index / COLUMNS) as f32 - (ROWS - 1) as f32 / 2.0;
            write!(
                nodes,
                "\n[[node]]\nid = \"00000000-0000-4000-8000-{index:012x}\"\nname = \"Object {index}\"\n\
                 {}\n{components}",
                self.transform(column, row)
            )
            .expect("a string takes any text");
        }
        nodes
    }

    /// Where the object at `column` and `row` of a grid centred on the view
    /// stands, a little apart from the next.
    fn transform(self, column: f32, row: f32) -> String {
        match self {
            Self::Sprites => format!(
                "dimension = \"2d\"\n\n[node.transform_2d]\nposition = [{:?}, {:?}]\nrotation = 0.0\n\
                 scale = [1.0, 1.0]\n",
                column * 0.18,
                row * 0.22,
            ),
            Self::Meshes => format!(
                "dimension = \"3d\"\n\n[node.transform_3d]\nposition = [{:?}, {:?}, 44.0]\n\
                 rotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
                column * 1.4,
                row * 1.4,
            ),
        }
    }
}

/// The command line tool with the importers and exporters the benchmark games use.
pub struct Exporter {
    root: PathBuf,
    tool: PathBuf,
}

impl Exporter {
    pub fn build(root: &Path) -> Result<Self, String> {
        let mut cargo = Command::new("cargo");
        cargo.current_dir(root).args([
            "build",
            "--locked",
            "-p",
            "acacia-cli",
            "--bin",
            "acacia",
            "--no-default-features",
            "--features",
            "build,import,acacia-import-obj,acacia-rendering2d,acacia-rendering3d,acacia-window",
        ]);
        succeed(&mut cargo)?;
        let executables = cargo_target_dir(root).join("debug");
        let tool = executables.join(format!("acacia{}", env::consts::EXE_SUFFIX));
        // The tool starts the import worker that lies beside it.
        let worker = fixture_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", "import-worker")?;
        copy(
            &worker,
            &executables.join(format!("acacia-import-worker{}", env::consts::EXE_SUFFIX)),
        )?;
        Ok(Self {
            root: root.to_path_buf(),
            tool,
        })
    }

    /// Exports `game` for the web and leaves its bundle at `site`.
    pub fn export_web(&self, game: &Game, site: &Path) -> Result<(), String> {
        let wasm_bindgen = fixture_env("ACACIA_WASM_BINDGEN_PATH", "wasm-bindgen")?;
        let scratch = tempfile::tempdir().map_err(|error| format!("create a folder for the game: {error}"))?;
        let project = scratch.path().join(game.sample);
        copy_clean_project_tree(&self.root.join("samples").join(game.sample), &project)
            .map_err(|error| error.to_string())?;
        configure_project_manifest(&project, game, &["acacia-window", "acacia-platform-web"], &[])?;
        seed_wasm_bindgen(&wasm_bindgen, &project)?;
        if let Some(objects) = game.objects {
            self.add_objects(&project, objects)?;
        }
        succeed(
            Command::new(&self.tool)
                .args(["build", "--target", "web", "--profile", "release", "--project"])
                .arg(&project)
                .env_remove("CARGO_BUILD_TARGET"),
        )?;
        copy_clean_project_tree(&project.join("builds/client/web/release/bundle"), site)
            .map_err(|error| error.to_string())
    }

    /// Exports `game` for Android or iOS Simulator in the release profile with
    /// the opt-in frame-timing reporter enabled, assembles the installable APK
    /// or Simulator `.app`, and copies it under `destination`.
    pub fn export_mobile(
        &self,
        game: &Game,
        target: TargetPlatform,
        launch: &[(&str, &str)],
        destination: &Path,
    ) -> Result<PreparedMobileApp, String> {
        let (target_arg, platform_package, bundle_suffix) = match target {
            TargetPlatform::Android => ("android", "acacia-platform-android", "android"),
            TargetPlatform::IosSimulator => ("ios-sim", "acacia-platform-ios-sim", "ios"),
            other => return Err(format!("unsupported mobile benchmark target: {}", other.as_str())),
        };
        let scratch = tempfile::tempdir().map_err(|error| format!("create a folder for the game: {error}"))?;
        let project = scratch.path().join(game.sample);
        copy_clean_project_tree(&self.root.join("samples").join(game.sample), &project)
            .map_err(|error| error.to_string())?;
        configure_project_manifest(
            &project,
            game,
            &["acacia-window", "acacia-platform-build", platform_package],
            launch,
        )?;
        if let Some(objects) = game.objects {
            self.add_objects(&project, objects)?;
        }
        succeed(
            Command::new(&self.tool)
                .args(["build", "--target", target_arg, "--profile", "release", "--project"])
                .arg(&project)
                .env(acacia_build::EnvOverrides::FRAME_TIMING, "1")
                .env_remove("CARGO_BUILD_TARGET"),
        )?;

        let manifest = ProjectManifest::load(&project).map_err(|error| format!("load project manifest: {error}"))?;
        let app_name = manifest.project.name;
        let bundle_project = project
            .join("builds/client")
            .join(target.package_token())
            .join(BuildProfile::Release.cargo_profile())
            .join("bundle")
            .join(format!("{app_name}-{bundle_suffix}"));
        let assembled = bundle::assemble_mobile_application(
            &bundle_project,
            &app_name,
            target,
            BuildProfile::Release,
            Some(Instant::now() + MOBILE_ASSEMBLY_TIMEOUT),
            &|| false,
        )
        .map_err(|error| format!("assemble {} application: {error}", target.as_str()))?;

        create(destination)?;
        let artifact_rel = if target == TargetPlatform::Android {
            let file_name = "app-release.apk".to_owned();
            copy(&assembled, &destination.join(&file_name))?;
            file_name
        } else {
            let dir_name = format!("{app_name}.app");
            copy_clean_project_tree(&assembled, &destination.join(&dir_name)).map_err(|error| error.to_string())?;
            dir_name
        };

        Ok(PreparedMobileApp {
            identifier: format!("com.acacia.{}", bundle::sanitize_identifier(&app_name)),
            app_name,
            artifact_rel,
        })
    }

    /// Imports what the objects draw, then places them in the game's world.
    fn add_objects(&self, project: &Path, objects: Objects) -> Result<(), String> {
        let assets = project.join("assets");
        match objects {
            Objects::Sprites => {
                copy(&self.root.join(SPRITE_IMAGE), &assets.join("sprite.png"))?;
                write(&assets.join("sprites.spriteatlas"), SPRITE_ATLAS)?;
            }
            Objects::Meshes => {
                write(&assets.join("cube.obj"), CUBE)?;
                write(&assets.join("cube.acaciadata"), CUBE_MATERIAL)?;
            }
        }
        succeed(Command::new(&self.tool).args(["import", "--project"]).arg(project))?;
        let imports = ProjectImportStore::open(project).map_err(|error| format!("open the game's imports: {error}"))?;
        let components = objects.components(&imports)?;

        let path = project.join(WORLD);
        let mut world = fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
        world.push_str(&objects.nodes(&components));
        write(&path, &world)
    }
}

/// Enable `packages` (and `acacia-import-obj` for mesh games) and write any
/// `[launch]` entries in the copied sample's `.acaprj` manifest.
pub fn configure_project_manifest(
    project: &Path,
    game: &Game,
    packages: &[&str],
    launch: &[(&str, &str)],
) -> Result<(), String> {
    let path = acacia_project::manifest::find_project_manifest(project)
        .map_err(|error| format!("find project manifest in {}: {error}", project.display()))?;
    let text = fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut manifest: toml::Table =
        toml::from_str(&text).map_err(|error| format!("parse {}: {error}", path.display()))?;
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .ok_or_else(|| format!("{} enables no packages", path.display()))?;
    let importer = matches!(game.objects, Some(Objects::Meshes)).then_some("acacia-import-obj");
    for package in packages.iter().copied().chain(importer) {
        if !enabled.iter().any(|entry| entry.as_str() == Some(package)) {
            enabled.push(package.into());
        }
    }
    if !launch.is_empty() {
        let launch_table = manifest
            .entry("launch")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| format!("{} has non-table [launch]", path.display()))?;
        for &(key, value) in launch {
            launch_table.insert(key.to_owned(), toml::Value::String(value.to_owned()));
        }
    }
    let text = toml::to_string(&manifest).map_err(|error| format!("write the game's manifest: {error}"))?;
    write(&path, &text)
}

/// The path a fixture of the benchmark's registry row is named by.
pub fn fixture_env(variable: &str, fixture_name: &str) -> Result<PathBuf, String> {
    env::var_os(variable)
        .map(PathBuf::from)
        .ok_or_else(|| format!("{variable} is not set; `just bench build` prepares fixture `{fixture_name}`"))
}

/// Puts the locked wasm-bindgen where the export looks before it would download one.
fn seed_wasm_bindgen(wasm_bindgen: &Path, project: &Path) -> Result<(), String> {
    let output = Command::new(wasm_bindgen)
        .arg("--version")
        .output()
        .map_err(|error| format!("start {}: {error}", wasm_bindgen.display()))?;
    let reported = String::from_utf8_lossy(&output.stdout);
    let version = reported
        .trim()
        .strip_prefix("wasm-bindgen ")
        .ok_or_else(|| format!("{} reports {reported:?} as its version", wasm_bindgen.display()))?;
    let folder = project
        .join("caches/builds/tools/wasm-bindgen")
        .join(version)
        .join("bin");
    create(&folder)?;
    copy(
        wasm_bindgen,
        &folder.join(format!("wasm-bindgen{}", env::consts::EXE_SUFFIX)),
    )
}

fn succeed(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("start {command:?}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} ended with {status}"))
    }
}

fn create(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|error| format!("create {}: {error}", folder.display()))
}

fn copy(source: &Path, destination: &Path) -> Result<(), String> {
    fs::copy(source, destination)
        .map(drop)
        .map_err(|error| format!("copy {} to {}: {error}", source.display(), destination.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "tests/bench_games/mod.rs"]
mod tests;
