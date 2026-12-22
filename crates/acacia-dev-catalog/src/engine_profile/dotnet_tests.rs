//! Whether an engine profile's build compiles any C# test a step's filter
//! names.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use acacia_engine_packages::{
    ResolvedEnginePackages,
    managed_sources::{ManagedProjectSources, ManagedSourceCatalog},
};

use super::EngineProfileError;
use crate::step_catalog::CatalogStep;

/// The property that narrows a C# build to an engine profile's packages.
const PACKAGE_DEFINES: &str = "AcaciaEnginePackageDefines";

/// The property a `dotnet test` filter reaches the test runner through.
const FILTER_PROPERTY: &str = "-p:VSTestTestCaseFilter=";

/// The C# test projects of the workspace at `root`, read when a step first
/// asks about one.
pub struct DotnetTests {
    root: PathBuf,
    catalog: Option<ManagedSourceCatalog>,
    sources: BTreeMap<PathBuf, Declarations>,
}

impl DotnetTests {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            catalog: None,
            sources: BTreeMap::new(),
        }
    }

    /// Whether every test `step`'s filter names is in a source `profile`'s
    /// build leaves out. A step is kept when this cannot be told: it has no
    /// filter or one in another form, its project is not split by package, it
    /// chooses the packages itself, or no source at all declares its tests.
    pub fn outside(
        &mut self,
        step: &CatalogStep,
        profile: &ResolvedEnginePackages,
    ) -> Result<bool, EngineProfileError> {
        let [program, verb, arguments @ ..] = step.command.as_slice() else {
            return Ok(false);
        };
        if program != "dotnet" || verb != "test" || chooses_packages(step) {
            return Ok(false);
        }
        let Some(terms) = filter_terms(arguments) else {
            return Ok(false);
        };
        let catalog = match self.catalog.take() {
            Some(catalog) => catalog,
            None => ManagedSourceCatalog::load(&self.root).map_err(EngineProfileError::ManagedSources)?,
        };
        let catalog = self.catalog.insert(catalog);
        let Some(project) = catalog
            .projects
            .iter()
            .find(|project| arguments.contains(&project.project))
        else {
            return Ok(false);
        };
        let enabled = profile.enabled().iter().cloned().collect::<BTreeSet<_>>();
        let built = project.selected_files(&enabled);
        let left_out = project.all_files().difference(&built).cloned().collect();
        Ok(!declares(&self.root, &mut self.sources, project, &built, &terms)?
            && declares(&self.root, &mut self.sources, project, &left_out, &terms)?)
    }
}

/// Whether `step` sets or unsets the packages its C# build compiles.
fn chooses_packages(step: &CatalogStep) -> bool {
    step.env.contains_key(PACKAGE_DEFINES)
        || step.unset.iter().any(|name| name == PACKAGE_DEFINES)
        || step.command.iter().any(|word| word.contains(PACKAGE_DEFINES))
}

/// Whether one of `files`, sources of `project`, declares a test one of
/// `terms` names.
fn declares(
    root: &Path,
    sources: &mut BTreeMap<PathBuf, Declarations>,
    project: &ManagedProjectSources,
    files: &BTreeSet<String>,
    terms: &[FilterTerm],
) -> Result<bool, EngineProfileError> {
    let folder = Path::new(&project.project).parent().unwrap_or(Path::new(""));
    for file in files {
        let path = root.join(folder).join(file);
        if !sources.contains_key(&path) {
            let text = std::fs::read_to_string(&path).map_err(|source| EngineProfileError::ReadDotnetSource {
                path: path.clone(),
                source,
            })?;
            sources.insert(path.clone(), Declarations::read(&text));
        }
        if sources[&path].names(terms) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One condition of a test filter, lowercase as the test runner ignores case.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum FilterTerm {
    /// `FullyQualifiedName=<name>`
    Is(String),
    /// `FullyQualifiedName~<part>`
    Contains(String),
}

impl FilterTerm {
    fn parse(text: &str) -> Option<Self> {
        let condition = text.strip_prefix("FullyQualifiedName")?;
        let (term, name): (fn(String) -> Self, _) = match condition.split_at_checked(1)? {
            ("=", name) => (Self::Is, name),
            ("~", name) => (Self::Contains, name),
            _ => return None,
        };
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.');
        (!name.is_empty() && name.bytes().all(plain)).then(|| term(name.to_ascii_lowercase()))
    }

    fn names(&self, test: &str) -> bool {
        match self {
            Self::Is(name) => test == name,
            Self::Contains(part) => test.contains(part.as_str()),
        }
    }
}

/// The conditions of the filter in a `dotnet test` command's `arguments`, any
/// of which selects a test. `None` without a filter, with two that differ, or
/// with a condition other than a [`FilterTerm`].
pub(super) fn filter_terms(arguments: &[String]) -> Option<Vec<FilterTerm>> {
    let options = arguments
        .windows(2)
        .filter(|words| words[0] == "--filter")
        .map(|words| words[1].as_str());
    let properties = arguments.iter().filter_map(|word| word.strip_prefix(FILTER_PROPERTY));
    let filters = options.chain(properties).collect::<BTreeSet<_>>();
    let filter = filters.first().filter(|_| filters.len() == 1)?;
    filter.split('|').map(FilterTerm::parse).collect()
}

/// The names one C# source declares, lowercase. A test's full name is a
/// namespace, a type and a public method of the source that declares it;
/// which goes with which is not kept, so a source may name more tests than it
/// has and never fewer.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Declarations {
    pub(super) namespaces: BTreeSet<String>,
    pub(super) types: BTreeSet<String>,
    pub(super) methods: BTreeSet<String>,
}

impl Declarations {
    pub(super) fn read(text: &str) -> Self {
        let mut declarations = Self::default();
        for line in text.lines().map(str::trim_start) {
            if line.starts_with("//") {
                continue;
            }
            if let Some(name) = line.strip_prefix("namespace ") {
                declarations.namespaces.insert(leading_name(name, "."));
            }
            for (at, keyword) in line.match_indices("class ") {
                if !line[..at].ends_with(is_name) {
                    declarations.types.insert(leading_name(&line[at + keyword.len()..], ""));
                }
            }
            if let Some((_, signature)) = line.split_once("public ") {
                declarations.methods.extend(called_names(signature));
            }
        }
        declarations
    }

    fn names(&self, terms: &[FilterTerm]) -> bool {
        self.namespaces.iter().any(|namespace| {
            self.types.iter().any(|class| {
                self.methods.iter().any(|method| {
                    let test = format!("{namespace}.{class}.{method}");
                    terms.iter().any(|term| term.names(&test))
                })
            })
        })
    }
}

fn is_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The name `text` starts with, in which the characters of `also` count too.
fn leading_name(text: &str, also: &str) -> String {
    text.trim_start()
        .chars()
        .take_while(|character| is_name(*character) || also.contains(*character))
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Every name in `signature` that a parameter or type parameter list follows.
fn called_names(signature: &str) -> impl Iterator<Item = String> {
    signature.match_indices(['(', '<']).filter_map(|(at, _)| {
        let before = &signature[..at];
        let name = &before[before.trim_end_matches(is_name).len()..];
        (!name.is_empty()).then(|| name.to_ascii_lowercase())
    })
}
