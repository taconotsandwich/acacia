mod record;
pub use record::{record_context, record_measurement, set_case};

mod instructions;
pub use instructions::Instructions;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Component, Path, PathBuf},
};

use acacia_asset::{AssetRegistryError, ProjectImportStore};

pub mod counting_alloc;

pub use counting_alloc::{
    MemoryOperations, ThreadCountingAllocator, allocations_during, bytes_allocated_during, measure_memory_operations,
    memory_operations_during, refusing_allocations_over,
};

const ENVIRONMENT: &str = "ACACIA_BENCH_SAMPLES";
/// The node file format a benchmark startup world must use.
pub const NODE_FILE_FORMAT: i64 = 0;

#[macro_export]
macro_rules! criterion_case {
    ($group:expr, $id:literal, $routine:expr $(,)?) => {{
        $crate::set_case($id);
        $group.bench_function($id, $routine);
    }};
}

#[macro_export]
macro_rules! criterion_parameterized_cases {
    ($group:expr, [$(($id:literal, $parameter:expr)),+ $(,)?], $routine:expr $(,)?) => {{
        $(
            $crate::set_case($id);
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
            $crate::set_case($id);
            let parameter = $parameter;
            ($setup)(&mut $group, &parameter);
            $group.bench_with_input($id, &parameter, $routine);
        )+
    }};
}

/// Why loading or querying benchmark sample projects failed.
#[derive(Debug, thiserror::Error)]
pub enum BenchmarkSampleError {
    #[error("invalid benchmark sample id '{id}'")]
    InvalidSampleId { id: String },
    #[error("benchmark sample '{id}' was required more than once")]
    DuplicateSampleId { id: String },
    #[error("at least one benchmark sample is required")]
    NoSamplesRequired,
    #[error("{variable} is required for every benchmark process")]
    MissingEnvironment { variable: &'static str },
    #[error("parse {variable}: {source}")]
    ParseEnvironment {
        variable: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "{variable} samples do not exactly match this benchmark target: \
         expected={expected:?}, actual={actual:?}"
    )]
    SampleSetMismatch {
        variable: &'static str,
        expected: BTreeSet<String>,
        actual: BTreeSet<String>,
    },
    #[error("{variable} does not contain required sample '{id}'")]
    MissingSampleEntry { variable: &'static str, id: String },
    #[error("sample '{id}' was not required during benchmark setup")]
    SampleNotRequired { id: String },
    #[error("benchmark sample '{id}' path must be absolute")]
    NonAbsolutePath { id: String },
    #[error("canonicalize benchmark sample '{id}' {}: {source}", path.display())]
    CanonicalizeSample {
        id: String,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("benchmark sample '{id}' path is not canonical: {}", path.display())]
    NonCanonicalPath { id: String, path: PathBuf },
    #[error("benchmark sample '{id}' does not match directory {}", path.display())]
    DirectoryNameMismatch { id: String, path: PathBuf },
    #[error("read {label} {}: {source}", path.display())]
    ReadFile {
        label: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{label} is empty: {}", path.display())]
    EmptyFile { label: &'static str, path: PathBuf },
    #[error("parse {}: {source}", path.display())]
    ParseToml {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{} has no build.startup_world", manifest_path.display())]
    MissingStartupWorld { manifest_path: PathBuf },
    #[error("startup world path is not project-relative: {relative}")]
    NonRelativeStartupWorld { relative: String },
    #[error("canonicalize startup world {}: {source}", path.display())]
    CanonicalizeStartupWorld {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("startup world escapes sample root: {}", path.display())]
    StartupWorldEscapesRoot { path: PathBuf },
    #[error("open project import store {}: {source}", root.display())]
    OpenImportStore {
        root: PathBuf,
        #[source]
        source: Box<AssetRegistryError>,
    },
    #[error("project import store has no active generation: {}", root.display())]
    NoActiveImportGeneration { root: PathBuf },
    #[error("serialize asset registry for generation {generation}: {source}")]
    SerializeAssetRegistry {
        generation: String,
        #[source]
        source: Box<AssetRegistryError>,
    },
    #[error("{} must use node-file format {expected}", path.display())]
    InvalidNodeFileFormat {
        path: PathBuf,
        expected: i64,
        actual: Option<i64>,
    },
}

#[derive(Clone, Debug)]
pub struct BenchmarkSamples {
    workload_seeds: BTreeMap<String, u64>,
}

impl BenchmarkSamples {
    pub fn require(ids: &[&str]) -> Result<Self, BenchmarkSampleError> {
        validate_requested_ids(ids)?;
        let raw =
            env::var(ENVIRONMENT).map_err(|_| BenchmarkSampleError::MissingEnvironment { variable: ENVIRONMENT })?;
        let values: BTreeMap<String, String> =
            serde_json::from_str(&raw).map_err(|source| BenchmarkSampleError::ParseEnvironment {
                variable: ENVIRONMENT,
                source,
            })?;
        validate_keys(&values, ids)?;
        let mut workload_seeds = BTreeMap::new();
        for id in ids {
            let value = values
                .get(*id)
                .ok_or_else(|| BenchmarkSampleError::MissingSampleEntry {
                    variable: ENVIRONMENT,
                    id: (*id).to_string(),
                })?;
            let seed = validate_sample(id, Path::new(value))?;
            workload_seeds.insert((*id).to_string(), seed);
        }
        Ok(Self { workload_seeds })
    }

    pub fn workload_seed(&self, id: &str) -> Result<u64, BenchmarkSampleError> {
        self.workload_seeds
            .get(id)
            .copied()
            .ok_or_else(|| BenchmarkSampleError::SampleNotRequired { id: id.to_string() })
    }
}

fn validate_requested_ids(ids: &[&str]) -> Result<(), BenchmarkSampleError> {
    let mut requested = BTreeSet::new();
    for id in ids {
        if !id
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return Err(BenchmarkSampleError::InvalidSampleId { id: (*id).to_string() });
        }
        if !requested.insert(*id) {
            return Err(BenchmarkSampleError::DuplicateSampleId { id: (*id).to_string() });
        }
    }
    if requested.is_empty() {
        return Err(BenchmarkSampleError::NoSamplesRequired);
    }
    Ok(())
}

fn validate_keys(values: &BTreeMap<String, String>, ids: &[&str]) -> Result<(), BenchmarkSampleError> {
    let actual = values.keys().cloned().collect::<BTreeSet<_>>();
    let expected = ids.iter().map(|id| (*id).to_string()).collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(BenchmarkSampleError::SampleSetMismatch {
            variable: ENVIRONMENT,
            expected,
            actual,
        });
    }
    Ok(())
}

fn validate_sample(id: &str, path: &Path) -> Result<u64, BenchmarkSampleError> {
    if !path.is_absolute() {
        return Err(BenchmarkSampleError::NonAbsolutePath { id: id.to_string() });
    }
    let root = fs::canonicalize(path).map_err(|source| BenchmarkSampleError::CanonicalizeSample {
        id: id.to_string(),
        path: path.to_path_buf(),
        source,
    })?;
    if root != path {
        return Err(BenchmarkSampleError::NonCanonicalPath {
            id: id.to_string(),
            path: path.to_path_buf(),
        });
    }
    if root.file_name().and_then(|name| name.to_str()) != Some(id) {
        return Err(BenchmarkSampleError::DirectoryNameMismatch {
            id: id.to_string(),
            path: root,
        });
    }
    let manifest_path = root.join(format!("{id}.acaprj"));
    let manifest_text = read_text(&manifest_path, "project manifest")?;
    let manifest: toml::Value = toml::from_str(&manifest_text).map_err(|source| BenchmarkSampleError::ParseToml {
        path: manifest_path.clone(),
        source,
    })?;
    let startup = manifest
        .get("build")
        .and_then(|build| build.get("startup_world"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| BenchmarkSampleError::MissingStartupWorld {
            manifest_path: manifest_path.clone(),
        })?;
    let startup_path = safe_project_path(&root, startup)?;
    let import_store = ProjectImportStore::open(&root).map_err(|source| BenchmarkSampleError::OpenImportStore {
        root: root.clone(),
        source: Box::new(source),
    })?;
    let generation = import_store
        .generation_sha256()
        .ok_or_else(|| BenchmarkSampleError::NoActiveImportGeneration { root: root.clone() })?;
    let registry_text =
        import_store
            .registry()
            .to_toml()
            .map_err(|source| BenchmarkSampleError::SerializeAssetRegistry {
                generation: generation.to_string(),
                source: Box::new(source),
            })?;
    let world_text = read_text(&startup_path, "startup world")?;
    let world = toml::from_str::<toml::Value>(&world_text).map_err(|source| BenchmarkSampleError::ParseToml {
        path: startup_path.clone(),
        source,
    })?;
    let format_version = world
        .get("node_file")
        .and_then(|header| header.get("format_version"))
        .and_then(toml::Value::as_integer);
    if format_version != Some(NODE_FILE_FORMAT) {
        return Err(BenchmarkSampleError::InvalidNodeFileFormat {
            path: startup_path,
            expected: NODE_FILE_FORMAT,
            actual: format_version,
        });
    }
    Ok(workload_seed(id, [&manifest_text, &registry_text, &world_text]))
}

fn workload_seed<'a>(id: &str, texts: impl IntoIterator<Item = &'a String>) -> u64 {
    let mut hasher = acacia_core::Fnv1a64::new();
    hasher.update(id.as_bytes());
    for text in texts {
        hasher.update(text.as_bytes());
    }
    hasher.finish()
}

fn safe_project_path(root: &Path, relative: &str) -> Result<PathBuf, BenchmarkSampleError> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir))
    {
        return Err(BenchmarkSampleError::NonRelativeStartupWorld {
            relative: relative.to_string(),
        });
    }
    let joined = root.join(path);
    let canonical = fs::canonicalize(&joined)
        .map_err(|source| BenchmarkSampleError::CanonicalizeStartupWorld { path: joined, source })?;
    if !canonical.starts_with(root) {
        return Err(BenchmarkSampleError::StartupWorldEscapesRoot { path: canonical });
    }
    Ok(canonical)
}

fn read_text(path: &Path, label: &'static str) -> Result<String, BenchmarkSampleError> {
    let text = fs::read_to_string(path).map_err(|source| BenchmarkSampleError::ReadFile {
        label,
        path: path.to_path_buf(),
        source,
    })?;
    if text.trim().is_empty() {
        return Err(BenchmarkSampleError::EmptyFile {
            label,
            path: path.to_path_buf(),
        });
    }
    Ok(text)
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

mod audio_plugin;
pub use audio_plugin::AudioPluginFixture;

pub mod audio_processor_fixture;
pub mod reflection_fixture;
pub mod wav_fixture;

pub mod midi_dls_fixture;
pub mod midi_file_fixture;

pub mod soundfield_fixture;

mod wait;
pub use wait::{run_checked, wait_until};
