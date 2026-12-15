//! The C# projects outside the Cargo workspace: what each holds, and which
//! of them a step builds.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, io,
    path::{Path, PathBuf},
};

use acacia_dev_support::git_source_files::GitSourceFilesError;
use roxmltree::{Document, Node};

use crate::{covering::owner, package_steps::request, step_catalog::CatalogStep};

#[derive(Debug)]
pub enum ManagedProjectError {
    Enumerate(GitSourceFilesError),
    DuplicateProject { name: String },
    ReadProject { file: String, source: io::Error },
    ParseProject { file: String, source: roxmltree::Error },
    ImportOutsideRoot { file: String, import: String },
}

impl fmt::Display for ManagedProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Enumerate(error) => error.fmt(f),
            Self::DuplicateProject { name } => write!(f, "two C# projects are named {name}"),
            Self::ReadProject { file, source } => write!(f, "read {file}: {source}"),
            Self::ParseProject { file, source } => write!(f, "parse {file}: {source}"),
            Self::ImportOutsideRoot { file, import } => {
                write!(f, "{file} imports {import} from outside the root")
            }
        }
    }
}

impl std::error::Error for ManagedProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Enumerate(error) => Some(error),
            Self::ReadProject { source, .. } => Some(source),
            Self::ParseProject { source, .. } => Some(source),
            Self::DuplicateProject { .. } | Self::ImportOutsideRoot { .. } => None,
        }
    }
}

impl From<GitSourceFilesError> for ManagedProjectError {
    fn from(error: GitSourceFilesError) -> Self {
        Self::Enumerate(error)
    }
}

/// A tracked `*.csproj` that no workspace member holds.
#[derive(Debug, Eq, PartialEq)]
pub struct Project {
    /// The project file's stem.
    pub name: String,
    /// The project file's folder, relative to the workspace root.
    pub folder: PathBuf,
    /// The files its items and the files it imports link from outside its
    /// folder: root-relative patterns where `*` matches within one segment.
    pub links: Vec<String>,
    /// The names of the projects it references.
    pub references: Vec<String>,
    /// Neither a test project nor an executable.
    pub library: bool,
}

/// The items whose `Include` names a file the project compiles, copies or
/// reads.
const LINKING_ITEMS: &[&str] = &["Compile", "None", "Content", "EmbeddedResource", "AdditionalFiles"];

/// The files MSBuild imports into every project in their folder or below it.
const DIRECTORY_FILES: &[&str] = &["Directory.Build.props", "Directory.Build.targets", "global.json"];

/// The tracked projects under `root` that no member of `members` holds.
pub fn projects(root: &Path, members: &[(PathBuf, String)]) -> Result<Vec<Project>, ManagedProjectError> {
    let files = acacia_dev_support::git_source_files::enumerate(
        root,
        ["--", "*.csproj"],
        "list the tracked C# projects",
        "git returned a non-UTF-8 C# project path",
        |command| command.output(),
        |path| owner(members, Path::new(&path)).is_none().then_some(path),
    )?;
    parse_projects(root, &files.into_iter().collect::<Vec<_>>())
}

/// Reads each of `files`, root-relative project paths, and the files it
/// imports.
pub fn parse_projects(root: &Path, files: &[String]) -> Result<Vec<Project>, ManagedProjectError> {
    let mut projects = Vec::<Project>::new();
    for file in files {
        let path = Path::new(file);
        let name = stem(file);
        if projects.iter().any(|project| project.name == name) {
            return Err(ManagedProjectError::DuplicateProject { name });
        }
        let mut project = Project {
            name,
            folder: path.parent().unwrap_or(Path::new("")).to_path_buf(),
            links: Vec::new(),
            references: Vec::new(),
            library: true,
        };
        read(root, file, &mut project, &mut BTreeSet::new())?;
        projects.push(project);
    }
    Ok(projects)
}

/// Adds what `file`, the project or a file it imports, says to `project`,
/// and `file` itself when it lies outside the project's folder. Item paths
/// are relative to the project's folder, import paths to the importing
/// file's.
fn read(
    root: &Path,
    file: &str,
    project: &mut Project,
    seen: &mut BTreeSet<String>,
) -> Result<(), ManagedProjectError> {
    if !seen.insert(file.to_owned()) {
        return Ok(());
    }
    if !Path::new(file).starts_with(&project.folder) {
        project.links.push(file.to_owned());
    }
    let text = std::fs::read_to_string(root.join(file)).map_err(|source| ManagedProjectError::ReadProject {
        file: file.to_owned(),
        source,
    })?;
    let document = Document::parse(&text).map_err(|source| ManagedProjectError::ParseProject {
        file: file.to_owned(),
        source,
    })?;
    let here = Path::new(file).parent().unwrap_or(Path::new(""));
    for node in document.descendants().filter(Node::is_element) {
        match node.tag_name().name() {
            "ProjectReference" => {
                if let Some(include) = node.attribute("Include").filter(|include| literal(include)) {
                    project.references.push(stem(include));
                }
            }
            "Import" if node.attribute("Sdk").is_none() => {
                if let Some(import) = node.attribute("Project").filter(|import| literal(import)) {
                    let path = join(here, import).ok_or_else(|| ManagedProjectError::ImportOutsideRoot {
                        file: file.to_owned(),
                        import: import.to_owned(),
                    })?;
                    read(root, &path, project, seen)?;
                }
            }
            "IsTestProject" if text_is(node, &["true"]) => project.library = false,
            "OutputType" if text_is(node, &["exe", "winexe"]) => project.library = false,
            tag if LINKING_ITEMS.contains(&tag) => {
                let includes = node.attribute("Include").unwrap_or_default().split(';');
                for include in includes.map(str::trim).filter(|include| literal(include)) {
                    if let Some(path) = join(&project.folder, include)
                        && !Path::new(&path).starts_with(&project.folder)
                    {
                        project.links.push(path);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// A path or pattern with no property or item expansion.
fn literal(value: &str) -> bool {
    !value.contains("$(") && !value.contains("@(")
}

fn text_is(node: Node, values: &[&str]) -> bool {
    let text = node.text().unwrap_or_default().trim();
    values.iter().any(|value| text.eq_ignore_ascii_case(value))
}

/// The file stem of a project path written with `/` or `\`.
fn stem(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.strip_suffix(".csproj").unwrap_or(file).to_owned()
}

/// `relative`, written with `/` or `\`, joined to `folder` with `.` and `..`
/// resolved; `None` when it climbs above the root.
fn join(folder: &Path, relative: &str) -> Option<String> {
    let mut parts = folder
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part.to_owned()),
        }
    }
    Some(parts.join("/"))
}

/// Whether `path` matches `pattern` segment by segment, `*` matching any
/// text within one segment.
fn link_matches(pattern: &str, path: &str) -> bool {
    let patterns = pattern.split('/').collect::<Vec<_>>();
    let segments = path.split('/').collect::<Vec<_>>();
    patterns.len() == segments.len()
        && patterns
            .iter()
            .zip(&segments)
            .all(|(pattern, segment)| segment_matches(pattern, segment))
}

fn segment_matches(pattern: &str, segment: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == segment,
        Some((prefix, rest)) => segment.strip_prefix(prefix).is_some_and(|tail| {
            (0..=tail.len()).any(|at| tail.is_char_boundary(at) && segment_matches(rest, &tail[at..]))
        }),
    }
}

/// The projects that hold `path`: the innermost one whose folder holds it,
/// those whose items or imports link it, and, for an MSBuild directory file,
/// every project in its folder or below it.
pub fn holders<'a>(projects: &'a [Project], path: &str) -> BTreeSet<&'a str> {
    let file = Path::new(path);
    let mut holders = projects
        .iter()
        .filter(|project| file.starts_with(&project.folder))
        .max_by_key(|project| project.folder.components().count())
        .map(|project| project.name.as_str())
        .into_iter()
        .collect::<BTreeSet<_>>();
    holders.extend(
        projects
            .iter()
            .filter(|project| project.links.iter().any(|link| link_matches(link, path)))
            .map(|project| project.name.as_str()),
    );
    if file
        .file_name()
        .is_some_and(|name| DIRECTORY_FILES.iter().any(|directory_file| name == *directory_file))
    {
        let folder = file.parent().unwrap_or(Path::new(""));
        holders.extend(
            projects
                .iter()
                .filter(|project| project.folder.starts_with(folder))
                .map(|project| project.name.as_str()),
        );
    }
    holders
}

/// The projects `step` builds: the one its `dotnet build` or `dotnet test`
/// names; every library when it is a cargo step that needs dotnet; what its
/// producers build; and every project those reference, to the end.
pub fn reach<'a>(
    step: &CatalogStep,
    steps: &BTreeMap<&str, &CatalogStep>,
    projects: &'a [Project],
) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut pending = vec![step];
    while let Some(step) = pending.pop() {
        if !visited.insert(step.id.as_str()) {
            continue;
        }
        reached.extend(built(step, projects));
        pending.extend(
            step.dependencies
                .iter()
                .filter_map(|id| steps.get(id.as_str()).copied()),
        );
    }
    let mut pending = reached.iter().copied().collect::<Vec<_>>();
    while let Some(name) = pending.pop() {
        let Some(project) = projects.iter().find(|project| project.name == name) else {
            continue;
        };
        for reference in &project.references {
            if let Some(referenced) = projects.iter().find(|project| project.name == *reference)
                && reached.insert(referenced.name.as_str())
            {
                pending.push(referenced.name.as_str());
            }
        }
    }
    reached
}

/// The projects `step`'s own command builds, references aside.
fn built<'a>(step: &CatalogStep, projects: &'a [Project]) -> Vec<&'a str> {
    if let [program, verb, arguments @ ..] = step.command.as_slice()
        && program == "dotnet"
        && matches!(verb.as_str(), "build" | "test")
    {
        let named = arguments
            .iter()
            .find(|argument| argument.ends_with(".csproj"))
            .and_then(|argument| join(Path::new(""), argument));
        return projects
            .iter()
            .filter(|project| {
                named.as_deref().map(PathBuf::from) == Some(project.folder.join(format!("{}.csproj", project.name)))
            })
            .map(|project| project.name.as_str())
            .collect();
    }
    if request(&step.command).is_some() && step.needs.iter().any(|need| need == "dotnet") {
        return projects
            .iter()
            .filter(|project| project.library)
            .map(|project| project.name.as_str())
            .collect();
    }
    Vec::new()
}

#[cfg(test)]
#[path = "../tests/covering/managed.rs"]
mod tests;
