use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Component, Path, PathBuf},
};

use acacia_asset::ProjectImportStore;

pub mod counting_alloc;

pub use counting_alloc::{allocations_during, ThreadCountingAllocator};

const ENVIRONMENT: &str = "ACACIA_BENCH_SAMPLES";
const SAMPLE_IDS: [&str; 4] = ["core", "2d-minimal", "3d-minimal", "rust-minimal"];
const NODE_FILE_FORMAT: i64 = 1;

#[macro_export]
macro_rules! criterion_case {
    ($group:expr, $id:literal, $routine:expr $(,)?) => {{
        $group.bench_function($id, $routine);
    }};
}

#[macro_export]
macro_rules! criterion_parameterized_cases {
    ($group:expr, [$(($id:literal, $parameter:expr)),+ $(,)?], $routine:expr $(,)?) => {{
        $(
            let parameter = $parameter;
            $group.bench_with_input($id, &parameter, $routine);
        )+
    }};
}

#[macro_export]
macro_rules! criterion_parameterized_cases_with_setup {
    (
        $group:expr,
        [$(($id:literal, $parameter:expr)),+ $(,)?],
        $setup:expr,
        $routine:expr $(,)?
    ) => {{
        $(
            let parameter = $parameter;
            ($setup)(&mut $group, &parameter);
            $group.bench_with_input($id, &parameter, $routine);
        )+
    }};
}

#[derive(Clone, Debug)]
pub struct BenchmarkSamples {
    workload_seeds: BTreeMap<String, u64>,
}

impl BenchmarkSamples {
    pub fn require(ids: &[&str]) -> Result<Self, String> {
        validate_requested_ids(ids)?;
        let raw = env::var(ENVIRONMENT)
            .map_err(|_| format!("{ENVIRONMENT} is required for every benchmark process"))?;
        let values: BTreeMap<String, String> =
            serde_json::from_str(&raw).map_err(|err| format!("parse {ENVIRONMENT}: {err}"))?;
        validate_keys(&values, ids)?;
        let mut workload_seeds = BTreeMap::new();
        for id in ids {
            let value = values
                .get(*id)
                .ok_or_else(|| format!("{ENVIRONMENT} does not contain required sample '{id}'"))?;
            let seed = validate_sample(id, Path::new(value))?;
            workload_seeds.insert((*id).to_string(), seed);
        }
        Ok(Self { workload_seeds })
    }

    pub fn workload_seed(&self, id: &str) -> Result<u64, String> {
        self.workload_seeds
            .get(id)
            .copied()
            .ok_or_else(|| format!("sample '{id}' was not required during benchmark setup"))
    }
}

fn validate_requested_ids(ids: &[&str]) -> Result<(), String> {
    let mut requested = BTreeSet::new();
    for id in ids {
        if !SAMPLE_IDS.contains(id) {
            return Err(format!("unknown benchmark sample id '{id}'"));
        }
        if !requested.insert(*id) {
            return Err(format!(
                "benchmark sample '{id}' was required more than once"
            ));
        }
    }
    if requested.is_empty() {
        return Err("at least one benchmark sample is required".to_string());
    }
    Ok(())
}

fn validate_keys(values: &BTreeMap<String, String>, ids: &[&str]) -> Result<(), String> {
    for id in values.keys() {
        if !SAMPLE_IDS.contains(&id.as_str()) {
            return Err(format!("{ENVIRONMENT} contains unknown sample '{id}'"));
        }
    }
    let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = ids.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(format!(
            "{ENVIRONMENT} samples do not exactly match this benchmark target: expected={expected:?}, actual={actual:?}"
        ));
    }
    Ok(())
}

fn validate_sample(id: &str, path: &Path) -> Result<u64, String> {
    if !path.is_absolute() {
        return Err(format!("benchmark sample '{id}' path must be absolute"));
    }
    let root = fs::canonicalize(path).map_err(|err| {
        format!(
            "canonicalize benchmark sample '{id}' {}: {err}",
            path.display()
        )
    })?;
    if root != path {
        return Err(format!(
            "benchmark sample '{id}' path is not canonical: {}",
            path.display()
        ));
    }
    if root.file_name().and_then(|name| name.to_str()) != Some(id) {
        return Err(format!(
            "benchmark sample '{id}' does not match directory {}",
            root.display()
        ));
    }
    let manifest_path = root.join("acacia.toml");
    let manifest_text = read_text(&manifest_path, "project manifest")?;
    let manifest: toml::Value = toml::from_str(&manifest_text)
        .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
    let startup = manifest
        .get("build")
        .and_then(|build| build.get("startup_world"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| format!("{} has no build.startup_world", manifest_path.display()))?;
    let startup_path = safe_project_path(&root, startup)?;
    let import_store = ProjectImportStore::open(&root)
        .map_err(|err| format!("open project import store {}: {err}", root.display()))?;
    let generation = import_store.generation_sha256().ok_or_else(|| {
        format!(
            "project import store has no active generation: {}",
            root.display()
        )
    })?;
    let registry_text = import_store
        .registry()
        .to_toml()
        .map_err(|err| format!("serialize asset registry for generation {generation}: {err}"))?;
    let world_text = read_text(&startup_path, "startup world")?;
    let world = toml::from_str::<toml::Value>(&world_text)
        .map_err(|err| format!("parse {}: {err}", startup_path.display()))?;
    let format_version = world
        .get("node_file")
        .and_then(|header| header.get("format_version"))
        .and_then(toml::Value::as_integer);
    if format_version != Some(NODE_FILE_FORMAT) {
        return Err(format!(
            "{} must use node-file format v1",
            startup_path.display()
        ));
    }
    Ok(workload_seed(
        id,
        [&manifest_text, &registry_text, &world_text],
    ))
}

fn workload_seed<'a>(id: &str, texts: impl IntoIterator<Item = &'a String>) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut seed = FNV_OFFSET;
    for byte in id
        .as_bytes()
        .iter()
        .copied()
        .chain(texts.into_iter().flat_map(|text| text.bytes()))
    {
        seed ^= u64::from(byte);
        seed = seed.wrapping_mul(FNV_PRIME);
    }
    seed
}

fn safe_project_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir))
    {
        return Err(format!(
            "startup world path is not project-relative: {relative}"
        ));
    }
    let joined = root.join(path);
    let canonical = fs::canonicalize(&joined)
        .map_err(|err| format!("canonicalize startup world {}: {err}", joined.display()))?;
    if !canonical.starts_with(root) {
        return Err(format!(
            "startup world escapes sample root: {}",
            canonical.display()
        ));
    }
    Ok(canonical)
}

fn read_text(path: &Path, label: &str) -> Result<String, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("read {label} {}: {err}", path.display()))?;
    if text.trim().is_empty() {
        return Err(format!("{label} is empty: {}", path.display()));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeGroup {
        ids: Vec<&'static str>,
        setup_values: Vec<u32>,
    }

    struct FakeBencher;

    impl FakeGroup {
        fn bench_function(&mut self, id: &'static str, mut routine: impl FnMut(&mut FakeBencher)) {
            self.ids.push(id);
            routine(&mut FakeBencher);
        }

        fn bench_with_input<T>(
            &mut self,
            id: &'static str,
            input: &T,
            mut routine: impl FnMut(&mut FakeBencher, &T),
        ) {
            self.ids.push(id);
            routine(&mut FakeBencher, input);
        }
    }

    #[test]
    fn case_macros_register_every_literal_id() {
        let mut group = FakeGroup::default();
        criterion_case!(group, "core.single", |_bencher| {});
        criterion_parameterized_cases!(
            group,
            [("core.small", 1_u32), ("core.large", 100_u32)],
            |_bencher, _value| {},
        );
        criterion_parameterized_cases_with_setup!(
            group,
            [("core.setup", 7_u32)],
            |case_group: &mut FakeGroup, &value| case_group.setup_values.push(value),
            |_bencher, _value| {},
        );
        assert_eq!(
            group.ids,
            ["core.single", "core.small", "core.large", "core.setup"]
        );
        assert_eq!(group.setup_values, [7]);
    }

    #[test]
    fn rejects_relative_or_unknown_sample_paths() {
        assert!(validate_sample("core", Path::new("samples/core")).is_err());
        let values = BTreeMap::from([("unknown".to_string(), "/tmp/unknown".to_string())]);
        assert!(validate_keys(&values, &["core"]).is_err());
    }

    #[test]
    fn requires_the_target_sample_set_exactly() {
        let values = BTreeMap::from([
            ("core".to_string(), "/tmp/core".to_string()),
            ("3d-minimal".to_string(), "/tmp/3d-minimal".to_string()),
        ]);
        assert!(validate_keys(&values, &["core", "3d-minimal"]).is_ok());
        assert!(validate_keys(&values, &["core"]).is_err());
        assert!(validate_requested_ids(&["core", "core"]).is_err());
    }
}
