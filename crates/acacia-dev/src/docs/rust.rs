//! The Rust half of the site: every public item a crate of the `acacia` facade
//! offers, found by walking rustdoc's JSON from the crate root. The crates come
//! from the facade's manifest, so a crate added to it needs no edit here.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::Path,
};

use cargo_metadata::{DependencyKind, Metadata, Package};
use serde::{de::IgnoredAny, Deserialize};

use super::{read_text, run, Content, Entry, Language};
use crate::cargo_inventory::workspace_metadata;

/// The rustdoc JSON format the walk reads. rustdoc may change it with any
/// toolchain bump, and a changed shape would otherwise read as an empty crate.
const RUSTDOC_FORMAT_VERSION: u32 = 61;

const FACADE: &str = "acacia";

/// Not a dependency of the facade: scripts depend on it directly.
const SCRIPT_CRATE: &str = "acacia-script-rs";

/// The script crate's library, which the site lists apart from the engine's.
pub(super) const SCRIPT_LIB: &str = "acacia_script_rs";

pub(super) fn entries(root: &Path, work: &Path) -> Result<Vec<Entry>, String> {
    let metadata = workspace_metadata(root)?;
    let crates = documented_crates(&metadata)?;
    // Its own target folder, so these flags do not invalidate the main build.
    let target = work.join("rustdoc");
    let mut command = crate::cargo_subcommand_command("doc");
    command
        .current_dir(root)
        .args(["--no-deps", "--lib", "--all-features"])
        .env("CARGO_TARGET_DIR", &target)
        // The pinned stable toolchain gates the JSON output behind this.
        .env("RUSTC_BOOTSTRAP", "1")
        .env("RUSTDOCFLAGS", "-Zunstable-options --output-format json");
    for package in crates.keys() {
        command.args(["-p", package]);
    }
    run(&mut command, "cargo doc")?;

    let mut entries = Vec::new();
    for lib in crates.values() {
        let path = target.join("doc").join(format!("{lib}.json"));
        let krate = parse_crate(&read_text(&path)?)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        entries.extend(crate_entries(&krate)?);
    }
    Ok(entries)
}

/// Package names and their library names. Asking the metadata for the library
/// names means JSON left over from a removed crate is never read.
fn documented_crates(metadata: &Metadata) -> Result<BTreeMap<String, String>, String> {
    let find = |name: &str| {
        metadata
            .packages
            .iter()
            .find(|package| package.name.as_str() == name)
            .ok_or_else(|| format!("workspace has no package {name}"))
    };
    let facade = find(FACADE)?;
    let mut crates = BTreeMap::new();
    let dependencies = facade
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind == DependencyKind::Normal && dependency.path.is_some())
        .map(|dependency| dependency.name.as_str());
    for name in dependencies.chain([FACADE, SCRIPT_CRATE]) {
        crates.insert(name.to_string(), lib_name(find(name)?)?);
    }
    if crates.get(SCRIPT_CRATE).map(String::as_str) != Some(SCRIPT_LIB) {
        return Err(format!("{SCRIPT_CRATE}'s library is not {SCRIPT_LIB}"));
    }
    Ok(crates)
}

fn lib_name(package: &Package) -> Result<String, String> {
    package
        .targets
        .iter()
        .find(|target| target.is_lib() || target.is_proc_macro())
        .map(|target| target.name.replace('-', "_"))
        .ok_or_else(|| format!("package {} has no library", package.name))
}

/// The part of rustdoc's JSON the walk reads.
#[derive(Debug, Deserialize)]
struct Crate {
    root: u32,
    index: HashMap<u32, Item>,
}

#[derive(Debug, Deserialize)]
struct Item {
    name: Option<String>,
    crate_id: u32,
    inner: Inner,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Inner {
    Module(Module),
    Use(Use),
    Struct(IgnoredAny),
    Enum(IgnoredAny),
    Union(IgnoredAny),
    Trait(IgnoredAny),
    TypeAlias(IgnoredAny),
    Function(IgnoredAny),
    Constant(IgnoredAny),
    Static(IgnoredAny),
    Macro(IgnoredAny),
    ProcMacro(IgnoredAny),
    // Fields, variants, impls and the rest: everything that lives on the page
    // of the item it belongs to.
    #[serde(untagged)]
    Other(IgnoredAny),
}

impl Inner {
    /// The kind of page this item gets, if it gets one.
    const fn page_kind(&self) -> Option<&'static str> {
        match self {
            Self::Struct(_) => Some("struct"),
            Self::Enum(_) => Some("enum"),
            Self::Union(_) => Some("union"),
            Self::Trait(_) => Some("trait"),
            Self::TypeAlias(_) => Some("type_alias"),
            Self::Function(_) => Some("function"),
            Self::Constant(_) => Some("constant"),
            Self::Static(_) => Some("static"),
            Self::Macro(_) | Self::ProcMacro(_) => Some("macro"),
            Self::Module(_) | Self::Use(_) | Self::Other(_) => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Module {
    items: Vec<u32>,
}

#[derive(Debug, Deserialize)]
struct Use {
    id: Option<u32>,
    name: String,
    is_glob: bool,
}

#[derive(Deserialize)]
struct FormatVersion {
    format_version: u32,
}

/// The version is read on its own first, so a changed format reports itself
/// rather than whatever field it broke.
fn parse_crate(json: &str) -> Result<Crate, String> {
    let header: FormatVersion = serde_json::from_str(json).map_err(|error| error.to_string())?;
    if header.format_version != RUSTDOC_FORMAT_VERSION {
        return Err(format!(
            "rustdoc JSON format {} is not the {RUSTDOC_FORMAT_VERSION} the docs walk reads; \
             check the walk against the new format, then update RUSTDOC_FORMAT_VERSION",
            header.format_version
        ));
    }
    serde_json::from_str(json).map_err(|error| error.to_string())
}

/// An item the walk reached, at the first path that reached it.
struct Found {
    kind: &'static str,
    name: String,
    modules: Vec<String>,
}

/// Breadth first, so an item reachable by several paths is listed at the
/// shortest. A `use` of an item of another crate is left to that crate's walk.
#[derive(Default)]
struct Walk {
    queue: VecDeque<(u32, Vec<String>)>,
    seen_modules: HashSet<u32>,
    found: HashMap<u32, Found>,
}

impl Walk {
    fn enter(&mut self, module: u32, modules: Vec<String>) {
        if self.seen_modules.insert(module) {
            self.queue.push_back((module, modules));
        }
    }

    fn add(&mut self, id: u32, kind: &'static str, name: &str, modules: &[String]) {
        self.found.entry(id).or_insert_with(|| Found {
            kind,
            name: name.to_string(),
            modules: modules.to_vec(),
        });
    }

    fn visit(&mut self, krate: &Crate, id: u32, modules: &[String]) {
        let Some(item) = krate.index.get(&id) else {
            return;
        };
        match &item.inner {
            Inner::Module(_) => {
                self.enter(
                    id,
                    joined(modules, item.name.as_deref().unwrap_or_default()),
                );
            }
            Inner::Use(target) => self.follow(krate, target, modules),
            inner => {
                if let (Some(kind), Some(name)) = (inner.page_kind(), &item.name) {
                    self.add(id, kind, name, modules);
                }
            }
        }
    }

    fn follow(&mut self, krate: &Crate, target: &Use, modules: &[String]) {
        let Some((id, item)) = target
            .id
            .and_then(|id| Some((id, krate.index.get(&id)?)))
            .filter(|(_, item)| item.crate_id == 0)
        else {
            return;
        };
        match (&item.inner, target.is_glob) {
            (Inner::Module(_), true) => self.enter(id, modules.to_vec()),
            (Inner::Module(_), false) => self.enter(id, joined(modules, &target.name)),
            // A glob of anything else brings in enum variants, which live on
            // their enum's page.
            (_, true) => {}
            (inner, false) => {
                if let Some(kind) = inner.page_kind() {
                    self.add(id, kind, &target.name, modules);
                }
            }
        }
    }
}

fn joined(modules: &[String], name: &str) -> Vec<String> {
    let mut joined = modules.to_vec();
    joined.push(name.to_string());
    joined
}

fn crate_entries(krate: &Crate) -> Result<Vec<Entry>, String> {
    let root = krate.index.get(&krate.root);
    let Some((Inner::Module(_), Some(lib))) = root.map(|item| (&item.inner, &item.name)) else {
        return Err(format!("root item {} is not a named module", krate.root));
    };
    let mut walk = Walk::default();
    walk.enter(krate.root, Vec::new());
    while let Some((module, modules)) = walk.queue.pop_front() {
        let Some(Inner::Module(body)) = krate.index.get(&module).map(|item| &item.inner) else {
            continue;
        };
        for &id in &body.items {
            walk.visit(krate, id, &modules);
        }
    }
    Ok(walk.found.values().map(|found| entry(lib, found)).collect())
}

fn entry(lib: &str, found: &Found) -> Entry {
    let Found {
        kind,
        name,
        modules,
    } = found;
    let path = std::iter::once(lib)
        .chain(modules.iter().map(String::as_str))
        .chain([name.as_str()])
        .collect::<Vec<_>>();
    // The kind keeps `Foo` the struct and `foo` the function apart on a
    // case-insensitive disk, and the modules keep the same name in two modules
    // apart.
    let folders = path[..path.len() - 1].join("/");
    Entry {
        language: Language::Rust,
        group: lib.to_string(),
        name: name.clone(),
        kind: (*kind).to_string(),
        path: path.join(Language::Rust.separator()),
        page: format!("api/{}/{folders}/{kind}.{name}.md", Language::Rust.folder()),
        content: Content::default(),
    }
}

#[cfg(test)]
#[path = "../tests/docs/rust/mod.rs"]
mod tests;
