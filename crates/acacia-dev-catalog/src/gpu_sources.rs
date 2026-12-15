use std::{
    collections::BTreeSet,
    fmt, io,
    path::{Path, PathBuf},
};

use acacia_dev_support::WorkspaceMetadataError;

use crate::{
    cargo_inventory::{CargoInventory, ModuleTest},
    cargo_selection::ExecutingTarget,
    source_modules::ModuleTree,
};

#[derive(Debug)]
pub enum GpuSourcesError {
    WorkspaceMetadata(WorkspaceMetadataError),
    MissingRoot { root: PathBuf },
    MissingTarget { target: String },
    ReadSource { path: PathBuf, source: io::Error },
    ParseSource { path: PathBuf, source: syn::Error },
}

impl fmt::Display for GpuSourcesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::MissingRoot { root } => write!(f, "GPU source root {} is absent from Cargo metadata", root.display()),
            Self::MissingTarget { target } => write!(f, "GPU source target {target} is absent from the inventory"),
            Self::ReadSource { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::ParseSource { path, source } => write!(f, "parse {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for GpuSourcesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceMetadata(error) => Some(error),
            Self::ReadSource { source, .. } => Some(source),
            Self::ParseSource { source, .. } => Some(source),
            Self::MissingRoot { .. } | Self::MissingTarget { .. } => None,
        }
    }
}

impl From<WorkspaceMetadataError> for GpuSourcesError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

#[path = "tests/gpu_inventory/data.rs"]
mod data;
pub(crate) use data::GPU_PROBE_TEST_SOURCE_INVENTORY;
#[cfg(test)]
pub(crate) use data::GPU_SOURCE_BINDINGS;

// Backend sources whose live tests require a particular platform.
const SOURCE_HOSTS: &[(&str, &str)] = &[
    ("crates/acacia-rhi-ash/src/tests/vulkan/interop/mod.rs", "linux-x86_64"),
    ("crates/acacia-video-vulkan/src/tests/backend.rs", "linux-x86_64"),
    ("crates/acacia-video-vulkan/src/tests/conformance.rs", "linux-x86_64"),
    (
        "crates/acacia-video-vulkan/src/tests/session/resources.rs",
        "linux-x86_64",
    ),
    ("crates/acacia-video-vulkan/src/tests/session/ring.rs", "linux-x86_64"),
    ("crates/acacia-cli/tests/integration/linux_export.rs", "linux-x86_64"),
    (
        "crates/acacia-cli/tests/integration/linux_editor_hierarchy.rs",
        "linux-x86_64",
    ),
];

/// The host gate under which a registered source's tests run live.
pub fn source_host(source: &str) -> &'static str {
    SOURCE_HOSTS
        .iter()
        .find_map(|(path, host)| (*path == source).then_some(*host))
        .unwrap_or("any")
}

pub struct SourceTest {
    #[cfg(test)]
    pub file: PathBuf,
    #[cfg(test)]
    pub root: PathBuf,
    pub package: String,
    pub target: ExecutingTarget,
    pub test: ModuleTest,
    pub host: &'static str,
}

/// The registered sources' named tests, using the same source placements,
/// target identities and feature gates as the single-owner guard, given the
/// workspace module tree.
pub fn tests(root: &Path, inventory: &CargoInventory, tree: &ModuleTree) -> Result<Vec<SourceTest>, GpuSourcesError> {
    let metadata = acacia_dev_support::workspace_metadata(root)?;
    let sources = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .map(Path::new)
        .collect::<BTreeSet<_>>();
    let mut tests = Vec::new();
    for placement in tree
        .placements
        .iter()
        .filter(|placement| sources.contains(placement.file.as_path()))
    {
        let (package, target) = metadata
            .packages
            .iter()
            .flat_map(|package| package.targets.iter().map(move |target| (package, target)))
            .find(|(_, target)| target.src_path.as_std_path() == root.join(&placement.root))
            .ok_or_else(|| GpuSourcesError::MissingRoot {
                root: placement.root.clone(),
            })?;
        let package = package.name.to_string();
        let kind = target
            .kind
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join("+");
        let built = inventory.packages[&package]
            .targets
            .iter()
            .find(|built| built.name == target.name && built.target_kind == kind)
            .ok_or_else(|| GpuSourcesError::MissingTarget {
                target: target.name.clone(),
            })?;
        let Some(executing) = crate::cargo_selection::target_identity(built) else {
            continue;
        };
        let host = placement.file.to_str().map_or("any", source_host);
        for (path, ignored) in gpu_source_tests(&root.join(&placement.file))? {
            let name = placement.module.iter().chain(&path).cloned().collect::<Vec<_>>();
            let gate = match name.as_slice() {
                [_] => None,
                [top, ..] => match built.modules.get(top) {
                    Some(gate) => gate.clone(),
                    None => continue,
                },
                [] => unreachable!("a test has a name"),
            };
            tests.push(SourceTest {
                #[cfg(test)]
                file: placement.file.clone(),
                #[cfg(test)]
                root: placement.root.clone(),
                package: package.clone(),
                target: executing.clone(),
                test: ModuleTest {
                    name: name.join("::"),
                    gate,
                    ignored,
                },
                host,
            });
        }
    }
    Ok(tests)
}

/// The `#[test]` functions of a file, by their path within it, and whether
/// each is ignored.
fn gpu_source_tests(path: &std::path::Path) -> Result<Vec<(Vec<String>, bool)>, GpuSourcesError> {
    let source = std::fs::read_to_string(path).map_err(|source| GpuSourcesError::ReadSource {
        path: path.to_path_buf(),
        source,
    })?;
    let syntax = syn::parse_file(&source).map_err(|source| GpuSourcesError::ParseSource {
        path: path.to_path_buf(),
        source,
    })?;
    let mut visitor = GpuSourceTestVisitor::default();
    syn::visit::Visit::visit_file(&mut visitor, &syntax);
    Ok(visitor.tests)
}

#[derive(Default)]
struct GpuSourceTestVisitor {
    module: Vec<String>,
    tests: Vec<(Vec<String>, bool)>,
}

impl<'ast> syn::visit::Visit<'ast> for GpuSourceTestVisitor {
    // A module in a file of its own is a placement of its own.
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if module.content.is_some() {
            self.module.push(syn::ext::IdentExt::unraw(&module.ident).to_string());
            syn::visit::visit_item_mod(self, module);
            self.module.pop();
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        let marked = |name: &str| function.attrs.iter().any(|attribute| attribute.path().is_ident(name));
        if marked("test") {
            let mut path = self.module.clone();
            path.push(syn::ext::IdentExt::unraw(&function.sig.ident).to_string());
            self.tests.push((path, marked("ignore")));
        }
    }
}
