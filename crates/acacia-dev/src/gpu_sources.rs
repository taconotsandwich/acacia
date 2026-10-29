#[cfg(test)]
use std::path::PathBuf;
use std::{collections::BTreeSet, path::Path};

use crate::{
    cargo_inventory::{CargoInventory, ModuleTest},
    cargo_selection::ExecutingTarget,
};

#[path = "tests/gpu_inventory/data.rs"]
mod data;
pub(crate) use data::GPU_PROBE_TEST_SOURCE_INVENTORY;
#[cfg(test)]
pub(crate) use data::GPU_SOURCE_BINDINGS;

pub(crate) struct SourceTest {
    #[cfg(test)]
    pub(crate) file: PathBuf,
    #[cfg(test)]
    pub(crate) root: PathBuf,
    pub(crate) package: String,
    pub(crate) target: ExecutingTarget,
    pub(crate) test: ModuleTest,
}

/// The registered sources' named tests, using the same source placements,
/// target identities and feature gates as the single-owner guard.
pub(crate) fn tests(root: &Path, inventory: &CargoInventory) -> Result<Vec<SourceTest>, String> {
    let metadata = crate::cargo_inventory::workspace_metadata(root)?;
    let roots = crate::source_modules::workspace_roots(root)?;
    let tree =
        crate::source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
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
            .ok_or_else(|| {
                format!(
                    "GPU source root {} is absent from Cargo metadata",
                    placement.root.display()
                )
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
            .ok_or_else(|| {
                format!(
                    "GPU source target {} is absent from the inventory",
                    target.name
                )
            })?;
        let Some(executing) = crate::cargo_selection::target_identity(built) else {
            continue;
        };
        for (path, ignored) in gpu_source_tests(&root.join(&placement.file))? {
            let name = placement
                .module
                .iter()
                .chain(&path)
                .cloned()
                .collect::<Vec<_>>();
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
            });
        }
    }
    Ok(tests)
}

/// The `#[test]` functions of a file, by their path within it, and whether
/// each is ignored.
fn gpu_source_tests(path: &std::path::Path) -> Result<Vec<(Vec<String>, bool)>, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let syntax =
        syn::parse_file(&source).map_err(|error| format!("parse {}: {error}", path.display()))?;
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
            self.module
                .push(syn::ext::IdentExt::unraw(&module.ident).to_string());
            syn::visit::visit_item_mod(self, module);
            self.module.pop();
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        let marked = |name: &str| {
            function
                .attrs
                .iter()
                .any(|attribute| attribute.path().is_ident(name))
        };
        if marked("test") {
            let mut path = self.module.clone();
            path.push(syn::ext::IdentExt::unraw(&function.sig.ident).to_string());
            self.tests.push((path, marked("ignore")));
        }
    }
}
