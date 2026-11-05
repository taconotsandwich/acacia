//! The Rust half of the site: every public item a crate of the `acacia` facade
//! offers, found by walking rustdoc's JSON from the crate root. The crates come
//! from the facade's manifest, so a crate added to it needs no edit here.

mod members;
mod model;
mod signature;

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::Path,
};

use cargo_metadata::{DependencyKind, Metadata, Package};
use serde::Deserialize;

use self::members::{Links, PlannedSection, content, plan_sections};
use self::model::{Crate, Inner, Use};
use super::{Content, Entry, Language, read_text, run, site_link};
use acacia_dev_support::workspace_metadata;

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
    let mut command = acacia_dev_support::cargo_subcommand_command("doc");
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

    let mut parsed = Vec::new();
    for lib in crates.values() {
        let path = target.join("doc").join(format!("{lib}.json"));
        let krate = parse_crate(&read_text(&path)?)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        parsed.push(krate);
    }
    crate_entries(&parsed)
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

/// The kind of page this item gets, if it gets one.
const fn page_kind(inner: &Inner) -> Option<&'static str> {
    match inner {
        Inner::Struct(_) => Some("struct"),
        Inner::Enum(_) => Some("enum"),
        Inner::Union(_) => Some("union"),
        Inner::Trait(_) => Some("trait"),
        Inner::TypeAlias(_) => Some("type_alias"),
        Inner::Function(_) => Some("function"),
        Inner::Constant { .. } => Some("constant"),
        Inner::Static(_) => Some("static"),
        Inner::Macro(_) | Inner::ProcMacro(_) => Some("macro"),
        // Fields, variants, impls and the rest live on the page of the item
        // they belong to.
        _ => None,
    }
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
                if let (Some(kind), Some(name)) = (page_kind(inner), &item.name) {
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
                if let Some(kind) = page_kind(inner) {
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

/// A crate's items, once its modules are walked, as `(id, entry)`. The entries
/// have no content yet.
fn walked_entries(krate: &Crate) -> Result<Vec<(u32, Entry)>, String> {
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
    Ok(walk
        .found
        .iter()
        .map(|(id, found)| (*id, entry(lib, found)))
        .collect())
}

/// An item's entry and its planned members.
struct Page {
    id: u32,
    entry: Entry,
    sections: Vec<PlannedSection>,
}

/// Doc links reach across crates, so every crate's pages and anchors are known
/// before any doc text is written.
fn crate_entries(crates: &[Crate]) -> Result<Vec<Entry>, String> {
    let mut planned = Vec::new();
    let mut by_path = HashMap::new();
    for krate in crates {
        let pages = plan_pages(krate)?;
        let mut local = HashMap::new();
        for page in &pages {
            let url = site_link(&page.entry.page, None);
            if let Some(summary) = krate.paths.get(&page.id) {
                by_path.insert(summary.path.join("::"), url.clone());
            }
            local.insert(page.id, url);
            for member in page.sections.iter().flat_map(|section| &section.members) {
                let url = site_link(&page.entry.page, Some(&member.anchor));
                local.insert(member.id, url);
            }
        }
        planned.push((krate, pages, local));
    }
    let mut entries = Vec::new();
    for (krate, pages, local) in planned {
        let links = Links {
            local: &local,
            by_path: &by_path,
            paths: &krate.paths,
        };
        for page in pages {
            let Some(item) = krate.index.get(&page.id) else {
                continue;
            };
            let mut entry = page.entry;
            entry.content = content(krate, item, &page.sections, &links);
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn plan_pages(krate: &Crate) -> Result<Vec<Page>, String> {
    let mut pages = Vec::new();
    for (id, entry) in walked_entries(krate)? {
        let sections = krate
            .index
            .get(&id)
            .map(|item| plan_sections(krate, item))
            .unwrap_or_default();
        pages.push(Page {
            id,
            entry,
            sections,
        });
    }
    Ok(pages)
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
