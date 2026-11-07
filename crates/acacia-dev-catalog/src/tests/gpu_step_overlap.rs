// A test of a GPU source that two steps run takes the GPU twice in one
// submission, so every such test has one owning step on each host.
#[test]
fn no_gpu_source_test_runs_in_two_steps() {
    let root = gpu_workspace_root();
    let inventory = crate::cargo_inventory::CargoInventory::workspace(&root)
        .expect("workspace Cargo target inventory");
    let packages = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .map(|source| owning_package(&root, source))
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
                        .any(|package| packages.contains(*package))
                })
                && gpu_hosts::gate_holds(&step.host)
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
    let mut runners = std::collections::BTreeMap::<(String, String), Vec<&str>>::new();
    let mut reached = std::collections::BTreeSet::new();
    let tree = crate::source_modules::workspace_tree(&root).expect("workspace module tree");
    for source in crate::gpu_sources::tests(&root, &inventory, &tree)
        .expect("registered GPU source tests")
        .into_iter()
        .filter(|source| gpu_hosts::source_runs_here(source.file.to_str().unwrap()))
    {
        let key = (source.root.display().to_string(), source.test.name.clone());
        let owners = runners.entry(key).or_default();
        for (id, cargo, selection, enabled) in &runs {
            if cargo.package == source.package
                && cargo.targets.contains(&source.target)
                && crate::cargo_selection::runs_test(selection, enabled, &source.test)
            {
                owners.push(*id);
                reached.insert(source.file.clone());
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
