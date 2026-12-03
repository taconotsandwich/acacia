use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use cargo_metadata::{CargoOpt, DependencyKind, Metadata, MetadataCommand, Node, PackageId};

const DOC: &str = "ARCHITECTURE.md";
const CATALOG: &str = "crates/acacia-engine-packages/catalog/packages.toml";
const MAX_LINES: usize = 150;
const SECTIONS: [(&str, bool); 9] = [
    ("Responsibilities", false),
    ("Layout", false),
    ("Key types", false),
    ("Flow", true),
    ("Invariants and decisions", false),
    ("Dependencies", false),
    ("Features", true),
    ("Testing", false),
    ("Entry points", false),
];
const RUNTIME_ROOTS: [&str; 6] = [
    "acacia",
    "acacia-runtime",
    "acacia-runtime-cdylib",
    "acacia-boot",
    "acacia-net-cdylib",
    "acacia-http-server-cdylib",
];
const TOOL_ROOTS: [&str; 6] = [
    "acacia-cli",
    "acacia-editor-app",
    "acacia-editor-cdylib",
    "acacia-editor-mcp",
    "acacia-launcher-app",
    "acacia-play-child",
];
const CITED_EXTENSIONS: [&str; 9] = ["rs", "cs", "toml", "wgsl", "just", "md", "tsv", "sh", "py"];

#[test]
fn every_workspace_member_has_a_template_architecture_doc() {
    let metadata = MetadataCommand::new()
        .features(CargoOpt::AllFeatures)
        .exec()
        .expect("cargo metadata should describe the acacia workspace");
    let root = metadata.workspace_root.as_std_path();
    let owners = package_owners(root);
    let runtime = reach(&metadata, &RUNTIME_ROOTS, &[DependencyKind::Normal]);
    let tooling = reach(
        &metadata,
        &[RUNTIME_ROOTS, TOOL_ROOTS].concat(),
        &[DependencyKind::Normal, DependencyKind::Build],
    );
    let mut problems = Vec::new();
    let mut member_dirs = BTreeSet::new();
    for package in metadata.workspace_packages() {
        let dir = package
            .manifest_path
            .parent()
            .and_then(|dir| dir.strip_prefix(&metadata.workspace_root).ok())
            .expect("a member's manifest lies inside the workspace")
            .as_std_path()
            .to_path_buf();
        let doc = dir.join(DOC);
        member_dirs.insert(dir);
        let Ok(text) = fs::read_to_string(root.join(&doc)) else {
            problems.push(format!("{}: missing for {}", doc.display(), package.name));
            continue;
        };
        let ids = match owners.get(package.name.as_str()) {
            Some(ids) => ids.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", "),
            None => "none".to_owned(),
        };
        let zone = if runtime.contains(&package.id) {
            "runtime"
        } else if tooling.contains(&package.id) {
            "tooling"
        } else {
            "dev"
        };
        let header = format!("Package: {ids}. Zone: {zone}.");
        problems.extend(doc_problems(&doc, &text, &package.name, &header));
    }
    for doc in crate_docs(root) {
        if !doc.parent().is_some_and(|dir| member_dirs.contains(dir)) {
            problems.push(format!("{}: not beside a workspace member's Cargo.toml", doc.display()));
        }
    }
    problems.sort();
    assert!(
        problems.is_empty(),
        "{} architecture doc problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn doc_problems(doc: &Path, text: &str, name: &str, header: &str) -> Vec<String> {
    let doc = doc.display();
    let lines: Vec<&str> = text.lines().collect();
    let mut problems = Vec::new();
    let title = format!("# {name}");
    if lines.first().copied() != Some(title.as_str()) {
        problems.push(format!("{doc}: the first line is not `{title}`"));
    }
    let packages: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.starts_with("Package:"))
        .collect();
    if packages != [header] {
        problems.push(format!(
            "{doc}: needs exactly one Package line {header:?}, found {packages:?}"
        ));
    }
    let headings: Vec<&str> = lines.iter().filter_map(|line| line.strip_prefix("## ")).collect();
    let expected: Vec<&str> = SECTIONS
        .iter()
        .filter(|(heading, optional)| !optional || headings.contains(heading))
        .map(|(heading, _)| *heading)
        .collect();
    if headings != expected {
        problems.push(format!(
            "{doc}: `## ` headings are {headings:?}, the template order needs {expected:?}"
        ));
    }
    if lines.len() > MAX_LINES {
        problems.push(format!("{doc}: {} lines, more than {MAX_LINES}", lines.len()));
    }
    for (index, line) in lines.iter().enumerate() {
        if cites_a_line(line) {
            problems.push(format!("{doc}: line {} cites a file line: {line}", index + 1));
        }
    }
    problems
}

fn cites_a_line(line: &str) -> bool {
    CITED_EXTENSIONS.iter().any(|extension| {
        let suffix = format!(".{extension}:");
        line.match_indices(&suffix)
            .any(|(at, _)| line[at + suffix.len()..].starts_with(|next: char| next.is_ascii_digit()))
    })
}

fn package_owners(root: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let catalog = fs::read_to_string(root.join(CATALOG))
        .expect("read the engine package catalog")
        .parse::<toml::Table>()
        .expect("parse the engine package catalog");
    let packages = catalog
        .get("packages")
        .and_then(toml::Value::as_array)
        .expect("the engine package catalog lists packages");
    let mut owners = BTreeMap::<String, BTreeSet<String>>::new();
    for package in packages {
        let id = package
            .get("id")
            .and_then(toml::Value::as_str)
            .expect("every engine package has an id");
        for key in ["crates", "editor_crates"] {
            for name in package.get(key).and_then(toml::Value::as_array).into_iter().flatten() {
                let name = name.as_str().expect("an engine package lists crates by name");
                owners.entry(name.to_owned()).or_default().insert(id.to_owned());
            }
        }
    }
    owners
}

fn reach<'a>(metadata: &'a Metadata, roots: &[&str], kinds: &[DependencyKind]) -> HashSet<&'a PackageId> {
    let nodes: HashMap<&PackageId, &Node> = metadata
        .resolve
        .as_ref()
        .expect("cargo metadata should include a resolved dependency graph")
        .nodes
        .iter()
        .map(|node| (&node.id, node))
        .collect();
    let mut reached: HashSet<&PackageId> = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| roots.contains(&package.name.as_str()))
        .map(|package| &package.id)
        .collect();
    assert_eq!(
        reached.len(),
        roots.len(),
        "every zone root {roots:?} is a workspace member"
    );
    let mut queue: Vec<&PackageId> = reached.iter().copied().collect();
    while let Some(id) = queue.pop() {
        for dep in &nodes[id].deps {
            if dep.dep_kinds.iter().any(|info| kinds.contains(&info.kind)) && reached.insert(&dep.pkg) {
                queue.push(&dep.pkg);
            }
        }
    }
    reached
}

fn crate_docs(root: &Path) -> BTreeSet<PathBuf> {
    acacia_dev_support::git_source_files::enumerate(
        root,
        ["--others", "--exclude-standard", "--", "crates"],
        "list the files under crates",
        "git returned a non-UTF-8 path under crates",
        |command| command.output(),
        |relative| {
            let path = PathBuf::from(relative);
            (path.file_name() == Some(OsStr::new(DOC))).then_some(path)
        },
    )
    .expect("list the architecture docs under crates")
}
