use super::{Build, EngineSource, PlayImageBenchmarkError, assert_reuse, build, project, source};
use crate::native_plugins::engine_snapshot::inventory;
use acacia_asset::hash_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const VERSION: u8 = 0;
const STATIC_FILES: [&str; 3] = ["Cargo.toml", "scripts/Cargo.toml", "scripts/src/lib.rs"];

fn project_files(name: &str) -> [String; 4] {
    [
        STATIC_FILES[0].to_owned(),
        crate::manifest::project_manifest_filename(name),
        STATIC_FILES[1].to_owned(),
        STATIC_FILES[2].to_owned(),
    ]
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prepared {
    version: u8,
    engine: EngineSource,
    sources: BTreeMap<PathBuf, String>,
    fixtures: BTreeMap<PathBuf, String>,
}

impl Prepared {
    pub fn prepare(destination: &Path, home: &Path) {
        fs::create_dir_all(destination).unwrap();
        let first = project(home, "first", 1);
        let second = project(home, "second", 2);
        let first_build = build(&first, false);
        let second_build = build(&second, false);
        assert_reuse(&first_build, &second_build);
        let mut fixtures = BTreeMap::new();
        for (name, project) in [("first", first), ("second", second)] {
            for relative in project_files(name) {
                let relative = PathBuf::from(name).join(relative);
                let output = destination.join("projects").join(&relative);
                fs::create_dir_all(output.parent().unwrap()).unwrap();
                fs::copy(project.join(relative.strip_prefix(name).unwrap()), &output).unwrap();
                if relative.ends_with("scripts/Cargo.toml") {
                    set_engine_path(&output, Path::new("../../../engine"));
                }
                fixtures.insert(relative, hash_file(&output).unwrap().to_string());
            }
        }
        let mut engine = source().unwrap();
        let sources = inventory(&engine.root).unwrap();
        engine.root = PathBuf::from("engine");
        let prepared = Self {
            version: VERSION,
            sources,
            engine,
            fixtures,
        };
        fs::write(
            destination.join("manifest.json"),
            serde_json::to_vec_pretty(&prepared).unwrap(),
        )
        .unwrap();
        fs::write(
            destination.join("validation.json"),
            serde_json::to_vec_pretty(&[first_build, second_build]).unwrap(),
        )
        .unwrap();
    }

    pub fn load(destination: &Path) -> Result<Self, PlayImageBenchmarkError> {
        let mut prepared: Self = serde_json::from_slice(&fs::read(destination.join("manifest.json"))?)?;
        if prepared.version != VERSION
            || prepared.engine.root != Path::new("engine")
            || prepared.fixtures.len() != (STATIC_FILES.len() + 1) * 2
            || prepared.sources.is_empty()
        {
            return Err(PlayImageBenchmarkError::InvalidManifest);
        }
        for name in ["first", "second"] {
            for relative in project_files(name) {
                let relative = PathBuf::from(name).join(relative);
                let expected = prepared
                    .fixtures
                    .get(&relative)
                    .ok_or_else(|| PlayImageBenchmarkError::MissingPreparedFile { path: relative.clone() })?;
                if &hash_file(&destination.join("projects").join(&relative))?.to_string() != expected {
                    return Err(PlayImageBenchmarkError::PreparedProjectChanged { path: relative });
                }
            }
        }
        prepared.engine.root = destination.canonicalize()?.join("engine");
        Ok(prepared)
    }

    pub fn require_source(&self) -> Result<(), PlayImageBenchmarkError> {
        let current = source()?;
        if current.root != self.engine.root
            || current.identity != self.engine.identity
            || inventory(&current.root)? != self.sources
        {
            return Err(PlayImageBenchmarkError::PreparedSourceChanged);
        }
        Ok(())
    }

    pub fn copy_projects(&self, destination: &Path, home: &Path) -> [PathBuf; 2] {
        for relative in self.fixtures.keys() {
            let output = home.join(relative);
            fs::create_dir_all(output.parent().unwrap()).unwrap();
            fs::copy(destination.join("projects").join(relative), &output).unwrap();
            if relative.ends_with("scripts/Cargo.toml") {
                set_engine_path(&output, &self.engine.root);
            }
        }
        [home.join("first"), home.join("second")]
    }

    pub fn source_digest(&self) -> String {
        acacia_asset::hash_bytes(&serde_json::to_vec(&(&self.engine.identity, &self.sources, &self.fixtures)).unwrap())
            .to_string()
    }

    pub fn run(&self, destination: &Path, home: &Path) -> [Build; 2] {
        let cache = acacia_paths::AcaciaPaths::discover().unwrap().native_build_cache_dir();
        assert!(
            cache.starts_with(home),
            "the benchmark must not use the real user cache"
        );
        let projects = self.copy_projects(destination, home);
        let first = build(&projects[0], true);
        let second = build(&projects[1], true);
        assert_reuse(&first, &second);
        [first, second]
    }
}

fn set_engine_path(path: &Path, engine: &Path) {
    let mut manifest: toml::Table = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    manifest["dependencies"]["acacia"]["path"] = engine.join("crates/acacia").to_string_lossy().into_owned().into();
    fs::write(path, toml::to_string(&manifest).unwrap()).unwrap();
}

#[cfg(test)]
#[path = "../../../tests/native_plugins/play_image_benchmark.rs"]
mod tests;
