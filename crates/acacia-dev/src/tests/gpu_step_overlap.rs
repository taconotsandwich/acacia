// A test of a GPU source that two steps run takes the GPU twice in one
// submission, so every such test has one owning step on each host.
#[test]
fn no_gpu_source_test_runs_in_two_steps() {
    let root = gpu_workspace_root();
    let inventory = crate::cargo_inventory::CargoInventory::workspace(&root)
        .expect("workspace Cargo target inventory");
    let packages = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .filter_map(|source| source.split('/').nth(1))
        .collect::<std::collections::BTreeSet<_>>();
    // The cargo test steps of those packages that this host runs.
    let steps = crate::step_catalog::live_catalog_steps()
        .into_iter()
        .filter(|step| {
            step.program() == "cargo"
                && crate::cargo_selection::command_selection(&step.args()).is_ok_and(|selection| {
                    selection
                        .cargo
                        .packages
                        .iter()
                        .any(|package| packages.contains(package))
                })
                && gpu_hosts::gate_holds(step.host.as_deref())
        })
        .collect::<Vec<_>>();
    let tests = crate::step_catalog::cargo_tests(&inventory, &steps)
        .expect("the cargo test steps of the GPU source packages");
    let runs = steps
        .iter()
        .filter_map(|step| {
            let test = tests.get(step.id.as_str()).filter(|test| !test.custom)?;
            let selection = crate::cargo_selection::command_selection(&step.args())
                .expect("a classified cargo test command parses");
            let enabled = crate::cargo_selection::enabled_features(
                &test.package,
                &inventory.packages[&test.package],
                &selection.cargo,
            )
            .expect("a classified cargo test command's features resolve");
            Some((step.id.as_str(), test, selection, enabled))
        })
        .collect::<Vec<_>>();
    let metadata =
        crate::cargo_inventory::workspace_metadata(&root).expect("workspace Cargo metadata");
    let roots = crate::source_modules::workspace_roots(&root).expect("workspace crate roots");
    let tree =
        crate::source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
    let mut runners = std::collections::BTreeMap::<(String, String), Vec<&str>>::new();
    let mut reached = std::collections::BTreeSet::new();
    for placement in tree.placements.iter().filter(|placement| {
        GPU_PROBE_TEST_SOURCE_INVENTORY.iter().any(|source| {
            gpu_hosts::source_runs_here(source) && placement.file == std::path::Path::new(source)
        })
    }) {
        let (package, target) = metadata
            .packages
            .iter()
            .flat_map(|package| package.targets.iter().map(move |target| (package, target)))
            .find(|(_, target)| target.src_path.as_std_path() == root.join(&placement.root))
            .expect("a placement's root is a target's crate root");
        let package = package.name.to_string();
        let kind = target
            .kind
            .iter()
            .map(ToString::to_string)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join("+");
        let built = inventory.packages[&package]
            .targets
            .iter()
            .find(|built| built.name == target.name && built.target_kind == kind)
            .expect("a crate root's target is in the Cargo inventory");
        let Some(executing) = crate::cargo_selection::target_identity(built) else {
            continue;
        };
        for (path, ignored) in gpu_source_tests(&root.join(&placement.file)) {
            let name = placement
                .module
                .iter()
                .chain(&path)
                .cloned()
                .collect::<Vec<_>>();
            // A test outside every top-level module is ungated; one in a
            // module whose cfgs the inventory cannot project is never built.
            let gate = match name.as_slice() {
                [_] => None,
                [top, ..] => match built.modules.get(top) {
                    Some(gate) => gate.clone(),
                    None => continue,
                },
                [] => unreachable!("a test has a name"),
            };
            let test = crate::cargo_inventory::ModuleTest {
                name: name.join("::"),
                gate,
                ignored,
            };
            let key = (placement.root.display().to_string(), test.name.clone());
            let owners = runners.entry(key).or_default();
            for (id, cargo, selection, enabled) in &runs {
                if cargo.package == package
                    && cargo.targets.contains(&executing)
                    && crate::cargo_selection::runs_test(selection, enabled, &test)
                {
                    owners.push(*id);
                    reached.insert(placement.file.clone());
                }
            }
        }
    }
    // A source none of whose tests a step runs means the names above went
    // wrong, which would pass every test as unshared.
    let unreached = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .filter(|source| {
            gpu_hosts::source_runs_here(source) && !reached.contains(std::path::Path::new(source))
        })
        .collect::<Vec<_>>();
    assert!(
        unreached.is_empty(),
        "no step here runs a test of {unreached:?}"
    );
    let shared = runners
        .iter()
        .filter(|(_, owners)| owners.len() > 1)
        .map(|((root, name), owners)| format!("{root} {name}: {owners:?}"))
        .collect::<Vec<_>>();
    assert!(
        shared.is_empty(),
        "GPU source tests that more than one step runs; keep each in its owning step:\n{}",
        shared.join("\n")
    );
}

/// The `#[test]` functions of a file, by their path within it, and whether
/// each is ignored.
fn gpu_source_tests(path: &std::path::Path) -> Vec<(Vec<String>, bool)> {
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let syntax = syn::parse_file(&source)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let mut visitor = GpuSourceTestVisitor::default();
    syn::visit::Visit::visit_file(&mut visitor, &syntax);
    visitor.tests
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
