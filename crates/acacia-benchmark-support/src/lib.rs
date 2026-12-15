mod record;
pub use record::{record_context, record_measurement, set_case};

mod instructions;
pub use instructions::Instructions;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt, fs, io,
    path::{Component, Path, PathBuf},
};

use acacia_asset::{AssetRegistryError, ProjectImportStore};

pub mod counting_alloc;

pub use counting_alloc::{ThreadCountingAllocator, allocations_during, bytes_allocated_during};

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
#[derive(Debug)]
pub enum BenchmarkSampleError {
    InvalidSampleId {
        id: String,
    },
    DuplicateSampleId {
        id: String,
    },
    NoSamplesRequired,
    MissingEnvironment {
        variable: &'static str,
    },
    ParseEnvironment {
        variable: &'static str,
        source: serde_json::Error,
    },
    SampleSetMismatch {
        variable: &'static str,
        expected: BTreeSet<String>,
        actual: BTreeSet<String>,
    },
    MissingSampleEntry {
        variable: &'static str,
        id: String,
    },
    SampleNotRequired {
        id: String,
    },
    NonAbsolutePath {
        id: String,
    },
    CanonicalizeSample {
        id: String,
        path: PathBuf,
        source: io::Error,
    },
    NonCanonicalPath {
        id: String,
        path: PathBuf,
    },
    DirectoryNameMismatch {
        id: String,
        path: PathBuf,
    },
    ReadFile {
        label: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    EmptyFile {
        label: &'static str,
        path: PathBuf,
    },
    ParseToml {
        path: PathBuf,
        source: toml::de::Error,
    },
    MissingStartupWorld {
        manifest_path: PathBuf,
    },
    NonRelativeStartupWorld {
        relative: String,
    },
    CanonicalizeStartupWorld {
        path: PathBuf,
        source: io::Error,
    },
    StartupWorldEscapesRoot {
        path: PathBuf,
    },
    OpenImportStore {
        root: PathBuf,
        source: Box<AssetRegistryError>,
    },
    NoActiveImportGeneration {
        root: PathBuf,
    },
    SerializeAssetRegistry {
        generation: String,
        source: Box<AssetRegistryError>,
    },
    InvalidNodeFileFormat {
        path: PathBuf,
        expected: i64,
        actual: Option<i64>,
    },
}

impl fmt::Display for BenchmarkSampleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleId { id } => write!(f, "invalid benchmark sample id '{id}'"),
            Self::DuplicateSampleId { id } => write!(f, "benchmark sample '{id}' was required more than once"),
            Self::NoSamplesRequired => f.write_str("at least one benchmark sample is required"),
            Self::MissingEnvironment { variable } => {
                write!(f, "{variable} is required for every benchmark process")
            }
            Self::ParseEnvironment { variable, source } => write!(f, "parse {variable}: {source}"),
            Self::SampleSetMismatch {
                variable,
                expected,
                actual,
            } => write!(
                f,
                "{variable} samples do not exactly match this benchmark target: expected={expected:?}, actual={actual:?}"
            ),
            Self::MissingSampleEntry { variable, id } => {
                write!(f, "{variable} does not contain required sample '{id}'")
            }
            Self::SampleNotRequired { id } => {
                write!(f, "sample '{id}' was not required during benchmark setup")
            }
            Self::NonAbsolutePath { id } => write!(f, "benchmark sample '{id}' path must be absolute"),
            Self::CanonicalizeSample { id, path, source } => {
                write!(f, "canonicalize benchmark sample '{id}' {}: {source}", path.display())
            }
            Self::NonCanonicalPath { id, path } => {
                write!(f, "benchmark sample '{id}' path is not canonical: {}", path.display())
            }
            Self::DirectoryNameMismatch { id, path } => {
                write!(f, "benchmark sample '{id}' does not match directory {}", path.display())
            }
            Self::ReadFile { label, path, source } => write!(f, "read {label} {}: {source}", path.display()),
            Self::EmptyFile { label, path } => write!(f, "{label} is empty: {}", path.display()),
            Self::ParseToml { path, source } => write!(f, "parse {}: {source}", path.display()),
            Self::MissingStartupWorld { manifest_path } => {
                write!(f, "{} has no build.startup_world", manifest_path.display())
            }
            Self::NonRelativeStartupWorld { relative } => {
                write!(f, "startup world path is not project-relative: {relative}")
            }
            Self::CanonicalizeStartupWorld { path, source } => {
                write!(f, "canonicalize startup world {}: {source}", path.display())
            }
            Self::StartupWorldEscapesRoot { path } => {
                write!(f, "startup world escapes sample root: {}", path.display())
            }
            Self::OpenImportStore { root, source } => {
                write!(f, "open project import store {}: {source}", root.display())
            }
            Self::NoActiveImportGeneration { root } => {
                write!(f, "project import store has no active generation: {}", root.display())
            }
            Self::SerializeAssetRegistry { generation, source } => {
                write!(f, "serialize asset registry for generation {generation}: {source}")
            }
            Self::InvalidNodeFileFormat { path, expected, .. } => {
                write!(f, "{} must use node-file format {expected}", path.display())
            }
        }
    }
}

impl std::error::Error for BenchmarkSampleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ParseEnvironment { source, .. } => Some(source),
            Self::CanonicalizeSample { source, .. }
            | Self::ReadFile { source, .. }
            | Self::CanonicalizeStartupWorld { source, .. } => Some(source),
            Self::ParseToml { source, .. } => Some(source),
            Self::OpenImportStore { source, .. } | Self::SerializeAssetRegistry { source, .. } => {
                Some(source.as_ref())
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BenchmarkSamples {
    workload_seeds: BTreeMap<String, u64>,
}

impl BenchmarkSamples {
    pub fn require(ids: &[&str]) -> Result<Self, BenchmarkSampleError> {
        validate_requested_ids(ids)?;
        let raw = env::var(ENVIRONMENT).map_err(|_| BenchmarkSampleError::MissingEnvironment {
            variable: ENVIRONMENT,
        })?;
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
    let manifest_path = root.join("acacia.toml");
    let manifest_text = read_text(&manifest_path, "project manifest")?;
    let manifest: toml::Value =
        toml::from_str(&manifest_text).map_err(|source| BenchmarkSampleError::ParseToml {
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
    let canonical = fs::canonicalize(&joined).map_err(|source| BenchmarkSampleError::CanonicalizeStartupWorld {
        path: joined,
        source,
    })?;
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
