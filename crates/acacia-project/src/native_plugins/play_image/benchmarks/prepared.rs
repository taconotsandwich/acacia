use super::{Build, EngineSource, assert_reuse, build, project, snapshot::inventory, source};
use acacia_asset::hash_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const FILES: [&str; 4] = [
    "Cargo.toml",
    "acacia.toml",
    "scripts/Cargo.toml",
    "scripts/src/lib.rs",
];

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
            for relative in FILES {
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
            version: 1,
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

    pub fn load(destination: &Path) -> Result<Self, String> {
        let mut prepared: Self = serde_json::from_slice(
            &fs::read(destination.join("manifest.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if prepared.version != 1
            || prepared.engine.root != Path::new("engine")
            || prepared.fixtures.len() != FILES.len() * 2
            || prepared.sources.is_empty()
        {
            return Err("invalid Play image benchmark manifest".into());
        }
        for name in ["first", "second"] {
            for relative in FILES {
                let relative = PathBuf::from(name).join(relative);
                let expected = prepared
                    .fixtures
                    .get(&relative)
                    .ok_or("missing prepared project file")?;
                if &hash_file(&destination.join("projects").join(&relative))
                    .map_err(|e| e.to_string())?
                    .to_string()
                    != expected
                {
                    return Err(format!("prepared project changed: {}", relative.display()));
                }
            }
        }
        prepared.engine.root = destination
            .canonicalize()
            .map_err(|error| error.to_string())?
            .join("engine");
        Ok(prepared)
    }

    pub fn require_source(&self) -> Result<(), String> {
        let current = source()?;
        if current.root != self.engine.root
            || current.identity != self.engine.identity
            || inventory(&current.root)? != self.sources
        {
            return Err(
                "the prepared Play image source changed; rebuild its benchmark fixture".into(),
            );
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
        acacia_asset::hash_bytes(
            &serde_json::to_vec(&(&self.engine.identity, &self.sources, &self.fixtures)).unwrap(),
        )
        .to_string()
    }

    pub fn run(&self, destination: &Path, home: &Path) -> [Build; 2] {
        let cache = acacia_paths::AcaciaPaths::discover()
            .unwrap()
            .native_build_cache_dir();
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
    manifest["dependencies"]["acacia-script-rs"]["path"] = engine
        .join("crates/acacia-script-rs")
        .to_string_lossy()
        .into_owned()
        .into();
    fs::write(path, toml::to_string(&manifest).unwrap()).unwrap();
}

#[cfg(test)]
#[path = "../../../tests/native_plugins/play_image_benchmark.rs"]
mod tests;
