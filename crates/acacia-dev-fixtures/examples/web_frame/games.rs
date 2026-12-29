//! The games the web benchmark plays: the sample projects, some with a grid
//! of objects in view, exported by the engine's own command line tool.

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_asset::ProjectImportStore;
use acacia_dev_fixtures::bench_project::copy_clean_project_tree;
use acacia_dev_support::cargo_target::cargo_target_dir;

const COLUMNS: u32 = 40;
const ROWS: u32 = 25;
const WORLD: &str = "assets/worlds/main.acacia";
const SPRITE_IMAGE: &str = "crates/acacia-build/src/tests/build/fixtures/compression.png";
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

pub(crate) struct Game {
    pub(crate) sample: &'static str,
    pub(crate) objects: Option<Objects>,
}

#[derive(Clone, Copy)]
pub(crate) enum Objects {
    Sprites,
    Meshes,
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
    fn nodes(self, components: &str) -> String {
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

/// The command line tool with the importers and the web export the games use.
pub(crate) struct Exporter {
    root: PathBuf,
    tool: PathBuf,
    wasm_bindgen: PathBuf,
}

impl Exporter {
    pub(crate) fn build(root: &Path) -> Result<Self, String> {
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
        let worker = fixture("ACACIA_IMPORT_FIXTURE_WORKER_PATH")?;
        copy(
            &worker,
            &executables.join(format!("acacia-import-worker{}", env::consts::EXE_SUFFIX)),
        )?;
        Ok(Self {
            root: root.to_path_buf(),
            tool,
            wasm_bindgen: fixture("ACACIA_WASM_BINDGEN_PATH")?,
        })
    }

    /// Exports `game` for the web and leaves its bundle at `site`.
    pub(crate) fn export(&self, game: &Game, site: &Path) -> Result<(), String> {
        let scratch = tempfile::tempdir().map_err(|error| format!("create a folder for the game: {error}"))?;
        let project = scratch.path().join(game.sample);
        copy_clean_project_tree(&self.root.join("samples").join(game.sample), &project)
            .map_err(|error| error.to_string())?;
        enable_packages(&project, game)?;
        self.seed_wasm_bindgen(&project)?;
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

    /// Puts the locked wasm-bindgen where the export looks before it would
    /// download one.
    fn seed_wasm_bindgen(&self, project: &Path) -> Result<(), String> {
        let output = Command::new(&self.wasm_bindgen)
            .arg("--version")
            .output()
            .map_err(|error| format!("start {}: {error}", self.wasm_bindgen.display()))?;
        let reported = String::from_utf8_lossy(&output.stdout);
        let version = reported
            .trim()
            .strip_prefix("wasm-bindgen ")
            .ok_or_else(|| format!("{} reports {reported:?} as its version", self.wasm_bindgen.display()))?;
        let folder = project
            .join("caches/builds/tools/wasm-bindgen")
            .join(version)
            .join("bin");
        create(&folder)?;
        copy(
            &self.wasm_bindgen,
            &folder.join(format!("wasm-bindgen{}", env::consts::EXE_SUFFIX)),
        )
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

/// The path a fixture of the benchmark's registry row is named by.
fn fixture(variable: &str) -> Result<PathBuf, String> {
    env::var_os(variable)
        .map(PathBuf::from)
        .ok_or_else(|| format!("{variable} is not set; `just bench build web-frame` prepares it"))
}

fn enable_packages(project: &Path, game: &Game) -> Result<(), String> {
    let path = acacia_project::manifest::find_project_manifest(project)
        .map_err(|error| format!("find project manifest in {}: {error}", project.display()))?;
    let text = fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut manifest: toml::Table =
        toml::from_str(&text).map_err(|error| format!("parse {}: {error}", path.display()))?;
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .ok_or_else(|| format!("{} enables no packages", path.display()))?;
    let importer = matches!(game.objects, Some(Objects::Meshes)).then_some("acacia-import-obj");
    for package in ["acacia-window", "acacia-platform-web"].into_iter().chain(importer) {
        enabled.push(package.into());
    }
    let text = toml::to_string(&manifest).map_err(|error| format!("write the game's manifest: {error}"))?;
    write(&path, &text)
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
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_objects_are_separate_nodes_around_the_middle_of_the_view() {
        for (objects, transform) in [(Objects::Sprites, "transform_2d"), (Objects::Meshes, "transform_3d")] {
            let world: toml::Table =
                toml::from_str(&objects.nodes("[node.components.Marker]\nValue = 1\n")).expect("a world's text");
            let nodes = world["node"].as_array().expect("the world's nodes");
            let mut ids = BTreeSet::new();
            let mut places = BTreeSet::new();
            let mut sum = [0.0, 0.0];
            for node in nodes {
                assert_eq!(node["components"]["Marker"]["Value"].as_integer(), Some(1));
                ids.insert(node["id"].as_str().expect("the node's id"));
                let position = &node[transform]["position"];
                places.insert(position.to_string());
                for (axis, sum) in sum.iter_mut().enumerate() {
                    *sum += position[axis].as_float().expect("a coordinate");
                }
            }
            assert_eq!((nodes.len(), ids.len(), places.len()), (1000, 1000, 1000));
            assert!(sum.iter().all(|sum| sum.abs() < 1e-3), "the grid leans by {sum:?}");
        }
    }
}
