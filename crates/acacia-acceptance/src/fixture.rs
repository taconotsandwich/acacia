mod identity;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    env, fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::EvidenceDigest;
use cucumber::gherkin::{Feature, Scenario, Step};

use identity::collect_fixture_identity;
pub(crate) use identity::fixture_content_digest;
pub use identity::fixture_inventory_digest;

const PROJECT_MANIFEST: &str = "acacia.toml";
const LOCAL_FIXTURE_STEP_PREFIX: &str = "the local fixture project ";
const SHARED_SAMPLE_STEP_PREFIX: &str = "the shared sample project ";
const TEMP_ATTEMPTS: u64 = 1_024;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FixtureSourceKind {
    Local,
    Shared,
}

impl FixtureSourceKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Shared => "shared",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "local" => Some(Self::Local),
            "shared" => Some(Self::Shared),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixtureIdentity {
    pub name: String,
    pub source_kind: FixtureSourceKind,
    pub source_path: PathBuf,
    pub content_digest: EvidenceDigest,
    pub files: Vec<FixtureFileIdentity>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixtureFileIdentity {
    pub relative_path: String,
    pub permission_mode: u32,
    pub byte_length: u64,
    pub content_digest: EvidenceDigest,
    pub contents: Vec<u8>,
}

impl FixtureIdentity {
    pub(crate) fn validate_current_source(&self) -> Result<(), FixtureIsolationError> {
        let source_path = fs::canonicalize(&self.source_path).map_err(|error| {
            FixtureIsolationError::new(format!(
                "canonicalize fixture source {}: {error}",
                self.source_path.display()
            ))
        })?;
        if source_path != self.source_path {
            return Err(FixtureIsolationError::new(format!(
                "fixture source {} no longer resolves to its captured path {}",
                self.source_path.display(),
                source_path.display()
            )));
        }
        let mut current_files = Vec::new();
        collect_fixture_identity(&source_path, &source_path, &mut current_files)?;
        if current_files != self.files
            || fixture_content_digest(&current_files) != self.content_digest
        {
            return Err(FixtureIsolationError::new(format!(
                "fixture source `{}` changed after its identity was captured",
                self.name
            )));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct FixtureWorkspace {
    source_root: PathBuf,
    working_root: PathBuf,
    temp_dir: ScenarioTempDir,
}

impl FixtureWorkspace {
    pub fn copy_from(source_root: &Path) -> Result<Self, FixtureIsolationError> {
        require_directory(source_root, "fixture source root")?;
        let source_root = fs::canonicalize(source_root).map_err(|error| {
            FixtureIsolationError::new(format!(
                "canonicalize fixture source {}: {error}",
                source_root.display()
            ))
        })?;
        let temp_dir = ScenarioTempDir::create()?;
        let working_root = temp_dir.path().join("project");
        copy_directory(&source_root, &working_root)?;
        Ok(Self {
            source_root,
            working_root,
            temp_dir,
        })
    }

    pub fn copy_from_identity(identity: &FixtureIdentity) -> Result<Self, FixtureIsolationError> {
        let workspace = Self::copy_from(&identity.source_path)?;
        let mut copied_files = Vec::new();
        collect_fixture_identity(
            &workspace.working_root,
            &workspace.working_root,
            &mut copied_files,
        )?;
        if copied_files != identity.files
            || fixture_content_digest(&copied_files) != identity.content_digest
        {
            return Err(FixtureIsolationError::new(format!(
                "isolated fixture `{}` does not match its resolved source identity",
                identity.name
            )));
        }
        Ok(workspace)
    }

    #[must_use]
    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    #[must_use]
    pub fn working_root(&self) -> &Path {
        &self.working_root
    }

    #[must_use]
    pub fn scenario_root(&self) -> &Path {
        self.temp_dir.path()
    }

    /// Remove the scenario directory explicitly so successful cleanup is
    /// observable before evidence is sealed. `Drop` retries if this fails.
    pub fn remove(mut self) -> Result<(), FixtureIsolationError> {
        self.temp_dir.remove()
    }
}

pub fn resolve_fixture_source(
    name: &str,
    source_kind: FixtureSourceKind,
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<PathBuf, FixtureIsolationError> {
    validate_fixture_name(name)?;
    let source = match source_kind {
        FixtureSourceKind::Local => local_fixtures.join(name),
        FixtureSourceKind::Shared => shared_samples.join(name),
    };
    validate_project_source(&source)
}

pub fn identify_fixture_source(
    name: &str,
    source_kind: FixtureSourceKind,
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<FixtureIdentity, FixtureIsolationError> {
    let source_path = resolve_fixture_source(name, source_kind, local_fixtures, shared_samples)?;
    let mut files = Vec::new();
    collect_fixture_identity(&source_path, &source_path, &mut files)?;
    Ok(FixtureIdentity {
        name: name.to_owned(),
        source_kind,
        source_path,
        content_digest: fixture_content_digest(&files),
        files,
    })
}

pub fn resolve_scenario_fixtures(
    features: &[Feature],
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<BTreeMap<String, FixtureIdentity>, FixtureIsolationError> {
    let selections = collect_scenario_fixture_selections(features)?;
    let mut identities_by_source: BTreeMap<(FixtureSourceKind, String), FixtureIdentity> =
        BTreeMap::new();
    let mut scenarios = BTreeMap::new();
    for (scenario_id, selection) in selections {
        let Some((source_kind, fixture_name)) = selection else {
            continue;
        };
        let cache_key = (source_kind, fixture_name.clone());
        let identity = if let Some(identity) = identities_by_source.get(&cache_key) {
            identity.clone()
        } else {
            let identity = identify_fixture_source(
                &fixture_name,
                source_kind,
                local_fixtures,
                shared_samples,
            )?;
            identities_by_source.insert(cache_key, identity.clone());
            identity
        };
        scenarios.insert(scenario_id, identity);
    }
    Ok(scenarios)
}

pub(crate) fn validate_scenario_fixture_inventory(
    features: &[Feature],
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), FixtureIsolationError> {
    let selections = collect_scenario_fixture_selections(features)?;
    let expected = selections
        .into_iter()
        .filter_map(|(scenario_id, selection)| selection.map(|selection| (scenario_id, selection)))
        .collect::<BTreeMap<_, _>>();
    let expected_ids = expected.keys().map(String::as_str).collect::<Vec<_>>();
    let actual_ids = fixtures.keys().map(String::as_str).collect::<Vec<_>>();
    if expected_ids != actual_ids {
        return Err(FixtureIsolationError::new(format!(
            "fixture identity inventory differs from explicit reviewed bindings; \
             expected={expected_ids:?}, actual={actual_ids:?}"
        )));
    }
    for (scenario_id, fixture) in fixtures {
        let (source_kind, fixture_name) = expected
            .get(scenario_id)
            .expect("exact fixture scenario inventory was checked");
        if fixture.source_kind != *source_kind || fixture.name != *fixture_name {
            return Err(FixtureIsolationError::new(format!(
                "fixture identity for scenario `{scenario_id}` is {} `{}`; expected {} `{}`",
                fixture.source_kind.as_str(),
                fixture.name,
                source_kind.as_str(),
                fixture_name
            )));
        }
    }
    Ok(())
}

type ScenarioFixtureSelection = Option<(FixtureSourceKind, String)>;

fn collect_scenario_fixture_selections(
    features: &[Feature],
) -> Result<BTreeMap<String, ScenarioFixtureSelection>, FixtureIsolationError> {
    let mut selections = BTreeMap::new();
    for feature in features {
        for scenario in &feature.scenarios {
            collect_scenario_fixture_selection(
                scenario,
                feature
                    .background
                    .as_ref()
                    .map(|background| background.steps.as_slice()),
                None,
                &mut selections,
            )?;
        }
        for rule in &feature.rules {
            for scenario in &rule.scenarios {
                collect_scenario_fixture_selection(
                    scenario,
                    feature
                        .background
                        .as_ref()
                        .map(|background| background.steps.as_slice()),
                    rule.background
                        .as_ref()
                        .map(|background| background.steps.as_slice()),
                    &mut selections,
                )?;
            }
        }
    }
    Ok(selections)
}

fn collect_scenario_fixture_selection(
    scenario: &Scenario,
    feature_background: Option<&[Step]>,
    rule_background: Option<&[Step]>,
    selections: &mut BTreeMap<String, ScenarioFixtureSelection>,
) -> Result<(), FixtureIsolationError> {
    let scenario_id = scenario
        .tags
        .iter()
        .filter_map(|tag| tag.strip_prefix("scenario:"))
        .collect::<Vec<_>>();
    let [scenario_id] = scenario_id.as_slice() else {
        return Err(FixtureIsolationError::new(format!(
            "scenario `{}` must have exactly one validated scenario ID before resolving fixtures",
            scenario.name
        )));
    };
    let fixture_selections = feature_background
        .into_iter()
        .flatten()
        .chain(rule_background.into_iter().flatten())
        .chain(scenario.steps.iter())
        .filter_map(|step| fixture_step_selection(&step.value))
        .collect::<Vec<_>>();
    let selection = match fixture_selections.as_slice() {
        [] => None,
        [(source_kind, fixture_name)] => Some((*source_kind, (*fixture_name).to_owned())),
        selections => {
            return Err(FixtureIsolationError::new(format!(
                "scenario `{scenario_id}` must resolve at most one explicit local-fixture or \
                 shared-sample step; found {}",
                selections.len()
            )));
        }
    };
    if selections
        .insert((*scenario_id).to_owned(), selection)
        .is_some()
    {
        return Err(FixtureIsolationError::new(format!(
            "duplicate scenario ID while resolving fixture authority: `{scenario_id}`"
        )));
    }
    Ok(())
}

pub(crate) fn fixture_step_selection(value: &str) -> Option<(FixtureSourceKind, &str)> {
    value
        .strip_prefix(LOCAL_FIXTURE_STEP_PREFIX)
        .map(|name| (FixtureSourceKind::Local, name))
        .or_else(|| {
            value
                .strip_prefix(SHARED_SAMPLE_STEP_PREFIX)
                .map(|name| (FixtureSourceKind::Shared, name))
        })
}

fn validate_fixture_name(name: &str) -> Result<(), FixtureIsolationError> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(FixtureIsolationError::new(format!(
            "fixture name `{name}` must contain only ASCII letters, digits, `-`, or `_`"
        )));
    }
    Ok(())
}

fn validate_project_source(path: &Path) -> Result<PathBuf, FixtureIsolationError> {
    require_directory(path, "fixture project root")?;
    require_regular_file(&path.join(PROJECT_MANIFEST), "fixture project manifest")?;
    fs::canonicalize(path).map_err(|error| {
        FixtureIsolationError::new(format!(
            "canonicalize fixture project {}: {error}",
            path.display()
        ))
    })
}

fn require_directory(path: &Path, label: &str) -> Result<(), FixtureIsolationError> {
    let metadata = symlink_metadata(path, label)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is a symbolic link",
            path.display()
        )));
    }
    if !file_type.is_dir() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is not a directory",
            path.display()
        )));
    }
    Ok(())
}

fn require_regular_file(path: &Path, label: &str) -> Result<(), FixtureIsolationError> {
    let metadata = symlink_metadata(path, label)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is a symbolic link",
            path.display()
        )));
    }
    if !file_type.is_file() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is not a regular file",
            path.display()
        )));
    }
    Ok(())
}

fn symlink_metadata(path: &Path, label: &str) -> Result<fs::Metadata, FixtureIsolationError> {
    fs::symlink_metadata(path).map_err(|error| {
        FixtureIsolationError::new(format!("inspect {label} {}: {error}", path.display()))
    })
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), FixtureIsolationError> {
    require_directory(source, "fixture directory")?;
    fs::create_dir(destination).map_err(|error| {
        FixtureIsolationError::new(format!(
            "create isolated fixture directory {}: {error}",
            destination.display()
        ))
    })?;

    let mut entries = fs::read_dir(source)
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "read fixture directory {}: {error}",
                source.display()
            ))
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "enumerate fixture directory {}: {error}",
                source.display()
            ))
        })?;
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let source_entry = entry.path();
        let destination_entry = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source_entry).map_err(|error| {
            FixtureIsolationError::new(format!(
                "inspect fixture entry {}: {error}",
                source_entry.display()
            ))
        })?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(FixtureIsolationError::new(format!(
                "fixture entry {} is a symbolic link",
                source_entry.display()
            )));
        }
        if file_type.is_dir() {
            copy_directory(&source_entry, &destination_entry)?;
        } else if file_type.is_file() {
            copy_regular_file(&source_entry, &destination_entry, &metadata)?;
        } else {
            return Err(FixtureIsolationError::new(format!(
                "fixture entry {} is not a regular file or directory",
                source_entry.display()
            )));
        }
    }
    Ok(())
}

fn copy_regular_file(
    source: &Path,
    destination: &Path,
    metadata: &fs::Metadata,
) -> Result<(), FixtureIsolationError> {
    let copied = fs::copy(source, destination).map_err(|error| {
        FixtureIsolationError::new(format!(
            "copy fixture file {} to {}: {error}",
            source.display(),
            destination.display()
        ))
    })?;
    if copied != metadata.len() {
        return Err(FixtureIsolationError::new(format!(
            "fixture file {} changed size while being copied: expected {} bytes, copied {copied}",
            source.display(),
            metadata.len()
        )));
    }
    fs::set_permissions(destination, metadata.permissions()).map_err(|error| {
        FixtureIsolationError::new(format!(
            "preserve fixture permissions on {}: {error}",
            destination.display()
        ))
    })
}

#[derive(Debug)]
struct ScenarioTempDir {
    path: Option<PathBuf>,
}

impl ScenarioTempDir {
    fn create() -> Result<Self, FixtureIsolationError> {
        Self::create_under(&env::temp_dir())
    }

    fn create_under(parent: &Path) -> Result<Self, FixtureIsolationError> {
        for _ in 0..TEMP_ATTEMPTS {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "acacia-acceptance-fixture-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let canonical = match fs::canonicalize(&path) {
                        Ok(canonical) => canonical,
                        Err(error) => {
                            _ = fs::remove_dir(&path);
                            return Err(FixtureIsolationError::new(format!(
                                "canonicalize scenario fixture directory {}: {error}",
                                path.display()
                            )));
                        }
                    };
                    return Ok(Self {
                        path: Some(canonical),
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(FixtureIsolationError::new(format!(
                        "create scenario fixture directory {}: {error}",
                        path.display()
                    )));
                }
            }
        }
        Err(FixtureIsolationError::new(format!(
            "could not create a unique scenario fixture directory under {}",
            parent.display()
        )))
    }

    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("scenario temporary directory was already removed")
    }

    fn remove(&mut self) -> Result<(), FixtureIsolationError> {
        let Some(path) = self.path.as_ref() else {
            return Ok(());
        };
        #[cfg(windows)]
        make_fixture_tree_writable(path).map_err(|error| {
            FixtureIsolationError::new(format!(
                "make scenario fixture directory removable {}: {error}",
                path.display()
            ))
        })?;
        match fs::remove_dir_all(path) {
            Ok(()) => {
                self.path = None;
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.path = None;
                Ok(())
            }
            Err(error) => Err(FixtureIsolationError::new(format!(
                "remove scenario fixture directory {}: {error}",
                path.display()
            ))),
        }
    }
}

#[cfg(windows)]
fn make_fixture_tree_writable(root: &Path) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            make_fixture_tree_writable(&path)?;
        }
        let mut permissions = metadata.permissions();
        if permissions.readonly() {
            permissions.set_readonly(false);
            fs::set_permissions(path, permissions)?;
        }
    }
    Ok(())
}

impl Drop for ScenarioTempDir {
    fn drop(&mut self) {
        _ = self.remove();
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixtureIsolationError {
    message: String,
}

impl FixtureIsolationError {
    fn new(message: String) -> Self {
        Self { message }
    }
}

impl fmt::Display for FixtureIsolationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FixtureIsolationError {}
