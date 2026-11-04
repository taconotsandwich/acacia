use crate::gpu_sources::{GPU_PROBE_TEST_SOURCE_INVENTORY, GPU_SOURCE_BINDINGS};

#[path = "gpu_inventory/hosts.rs"]
mod gpu_hosts;

#[test]
fn gpu_probe_test_source_inventory_is_derived_and_exact() {
    let root = gpu_workspace_root();
    let rust_sources = collect_rust_sources(&root);
    let companions = redirect_companions(&root);
    let discovered = rust_sources
        .iter()
        .filter(|path| source_contains_gpu_probe_test(path, &companions))
        .map(|path| {
            path.strip_prefix(&root)
                .expect("crate source is beneath workspace root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<std::collections::BTreeSet<_>>();
    let expected = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .map(|path| (*path).to_owned())
        .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(
        discovered, expected,
        "real-GPU test source inventory drifted; add required-mode execution in the same change"
    );
}

#[test]
fn every_discovered_gpu_source_has_one_required_step() {
    let expected = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let dispositions = GPU_SOURCE_BINDINGS
        .iter()
        .map(|(source, _)| *source)
        .collect::<Vec<_>>();
    let bound = dispositions
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        dispositions.len(),
        bound.len(),
        "duplicate GPU source binding"
    );
    assert_eq!(
        bound, expected,
        "every discovered GPU source needs a required GPU step"
    );

    // The GPU gates: the libtest steps that pin a GPU adapter.
    let steps = crate::step_catalog::live_catalog_steps()
        .into_iter()
        .filter(|step| {
            step.probe
                .as_deref()
                .is_some_and(|probe| probe.starts_with("gpu-adapter-"))
                && step.kind.as_deref() == Some("libtest")
        })
        .collect::<Vec<_>>();
    let inventory = crate::cargo_inventory::CargoInventory::workspace(&gpu_workspace_root())
        .expect("workspace Cargo target inventory");
    let tests =
        crate::step_catalog::cargo_tests(&inventory, &steps).expect("the GPU cargo test steps");
    let bindings = GPU_SOURCE_BINDINGS
        .iter()
        .flat_map(|(source, ids)| ids.iter().map(move |id| (source, id)));
    for (source, id) in bindings {
        let step = steps
            .iter()
            .find(|step| step.id == *id)
            .unwrap_or_else(|| panic!("{source} maps to missing GPU step {id}"));
        let package = owning_package(&gpu_workspace_root(), source);
        let package = package.as_str();
        let test = tests
            .get(id)
            .filter(|test| test.package == package)
            .unwrap_or_else(|| {
                panic!("{source} maps to {id}, but that step does not execute {package}")
            });
        // The parse the classification used: a step that names no target runs
        // whatever its package's defaults are, which is inexact.
        let args = step.args();
        let selection = if test.custom {
            crate::cargo_selection::custom_harness_command_selection(&args)
        } else {
            crate::cargo_selection::command_selection(&args)
        }
        .expect("a classified cargo test command parses");
        assert!(
            !selection.cargo.targets.is_empty(),
            "{source} maps to an inexact Cargo target in {id}"
        );
        // One integration test binary holds all of a package's integration
        // tests, so the target alone does not pin the source: the step must
        // also run a test of the source's part of that binary.
        if let Some(part) = integration_test_part(source) {
            let metadata = inventory
                .packages
                .get(package)
                .expect("a GPU step's package is in the Cargo inventory");
            let enabled =
                crate::cargo_selection::enabled_features(package, metadata, &selection.cargo)
                    .expect("a classified cargo test command's features resolve");
            let integration = metadata
                .targets
                .iter()
                .find(|target| target.name == "integration")
                .expect("a source under tests/integration has an integration target");
            // Whether the step runs a test of the binary that the source
            // part holds: one at the crate root for the root, one whose
            // path starts with the module's name for a module.
            let reached = integration
                .ungated_tests
                .iter()
                .map(|test| (None, test))
                .chain(
                    integration
                        .module_feature_gates
                        .values()
                        .flat_map(|module| {
                            module
                                .tests
                                .iter()
                                .map(|test| (Some(&module.predicate), test))
                        }),
                )
                .any(|(gate, test)| {
                    gate.is_none_or(|gate| gate.matches(&enabled))
                        && crate::cargo_selection::runs_test(&selection, &enabled, test)
                        && match part {
                            BinaryPart::Root => !test.name.contains("::"),
                            BinaryPart::Module(module) => test
                                .name
                                .strip_prefix(module)
                                .is_some_and(|rest| rest.starts_with("::")),
                        }
                });
            assert!(
                reached,
                "{source} maps to {id}, which runs none of its tests"
            );
        }
    }
    // Exactly one step runs on each source's supported host.
    for (source, ids) in GPU_SOURCE_BINDINGS {
        if !source.starts_with("crates/acacia-rhi-wgpu/")
            && !source.starts_with("crates/acacia-gpu-test-support/")
        {
            assert_eq!(ids.len(), 1, "{source} needs one adapter-neutral GPU step");
            let step = steps.iter().find(|step| step.id == ids[0]).unwrap();
            let args = step.args();
            let selection = crate::cargo_selection::command_selection(&args)
                .expect("a classified GPU test command parses");
            let package = owning_package(&gpu_workspace_root(), source);
            let metadata = &inventory.packages[&package];
            let enabled =
                crate::cargo_selection::enabled_features(&package, metadata, &selection.cargo)
                    .expect("the GPU step's features resolve");
            let timestamps = enabled.iter().any(|feature| {
                metadata.features.get(feature).is_some_and(|members| {
                    members
                        .iter()
                        .any(|member| member.ends_with("/profiler-gpu"))
                })
            });
            let literal = |name: &str, value: &str| {
                step.env.get(name) == Some(&crate::step_catalog::EnvValue::Literal(value.into()))
            };
            let hardware_timing = selection.ignored_only
                && timestamps
                && step.exclusive
                && literal("ACACIA_REQUIRE_GPU", "1")
                && literal("ACACIA_GPU_TEST_ADAPTER", "hardware");
            assert_eq!(
                step.probe.as_deref(),
                Some(if hardware_timing { "gpu-adapter-hardware" } else { "gpu-adapter-any" }),
                "{source} needs either an adapter-neutral correctness owner or an isolated hardware timestamp measurement"
            );
        }
        let here = steps
            .iter()
            .filter(|step| {
                ids.contains(&step.id.as_str()) && gpu_hosts::gate_holds(step.host.as_deref())
            })
            .count();
        let expected_here = usize::from(gpu_hosts::source_runs_here(source));
        assert_eq!(
            here, expected_here,
            "{source} needs one of {ids:?} gated to its supported host"
        );
    }
}

/// The part of its package's integration test binary that a source is.
enum BinaryPart<'a> {
    /// `crates/<package>/tests/integration/main.rs`, the crate root.
    Root,
    /// `<m>` for `crates/<package>/tests/integration/<m>.rs` and for every
    /// file under `crates/<package>/tests/integration/<m>/`.
    Module(&'a str),
}

fn integration_test_part(source: &str) -> Option<BinaryPart<'_>> {
    let (_, path) = source.strip_prefix("crates/")?.split_once('/')?;
    let file = path.strip_prefix("tests/integration/")?;
    if file == "main.rs" {
        return Some(BinaryPart::Root);
    }
    let module = file
        .split_once('/')
        .map_or(file, |(directory, _)| directory);
    Some(BinaryPart::Module(
        module.strip_suffix(".rs").unwrap_or(module),
    ))
}

/// The package whose manifest is the nearest above `source`, which a
/// source nested in another package's folder belongs to.
fn owning_package(root: &std::path::Path, source: &str) -> String {
    root.join(source)
        .ancestors()
        .skip(1)
        .find_map(|dir| {
            let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
            let manifest = manifest.parse::<toml::Table>().ok()?;
            Some(manifest.get("package")?.get("name")?.as_str()?.to_owned())
        })
        .unwrap_or_else(|| panic!("{source} lies in no Cargo package"))
}

fn gpu_workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn collect_rust_sources(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    crate::git_source_files::enumerate(
        root,
        ["crates"],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = std::path::PathBuf::from(relative);
            (root.join(&relative).is_file()
                && relative.extension() == Some(std::ffi::OsStr::new("rs")))
            .then_some(relative)
        },
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .into_iter()
    .map(|relative| root.join(relative))
    .collect()
}

fn source_contains_gpu_probe_test(path: &std::path::Path, companions: &RedirectCompanions) -> bool {
    let functions = gpu_probe_functions(path);
    let probes = probe_names_across_redirect(path, &functions, companions);
    functions.iter().any(|function| {
        function.is_test
            && (function.direct_probe
                || function.calls.iter().any(|called| probes.contains(called)))
    })
}

type RedirectCompanions =
    std::collections::BTreeMap<std::path::PathBuf, std::collections::BTreeSet<std::path::PathBuf>>;

// A `#[cfg(test)] #[path = "..."] mod tests;` redirect splits what used to be one file in two:
// the `#[cfg(test)]` probe helpers stay beside the engine code while the tests move under
// `src/tests/`. Probe propagation is per file, so pair the halves back up before propagating,
// with each `#[path]` resolved where rustc resolves it.
fn redirect_companions(root: &std::path::Path) -> RedirectCompanions {
    let roots = crate::source_modules::workspace_roots(root).expect("workspace crate roots");
    let tree =
        crate::source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
    assert!(
        tree.errors.is_empty(),
        "module wiring the walk cannot place: {:?}",
        tree.errors
    );
    let mut companions = RedirectCompanions::new();
    for wiring in tree.wiring.iter().filter(|wiring| !wiring.spliced) {
        let (source, target) = (root.join(&wiring.file), root.join(&wiring.resolved));
        if !target.is_file() {
            continue;
        }
        companions
            .entry(source.clone())
            .or_default()
            .insert(target.clone());
        companions.entry(target).or_default().insert(source);
    }
    companions
}

fn probe_names_across_redirect(
    path: &std::path::Path,
    functions: &[GpuProbeFunction],
    companions: &RedirectCompanions,
) -> std::collections::BTreeSet<String> {
    let mut unit = functions.to_vec();
    for companion in companions.get(path).into_iter().flatten() {
        unit.extend(gpu_probe_functions(companion));
    }
    propagated_probe_functions(&unit)
}

fn gpu_probe_functions(path: &std::path::Path) -> Vec<GpuProbeFunction> {
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let syntax = syn::parse_file(&source)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let mut visitor = GpuProbeTestVisitor {
        functions: Vec::new(),
    };
    syn::visit::Visit::visit_file(&mut visitor, &syntax);
    visitor.functions
}

fn propagated_probe_functions(
    functions: &[GpuProbeFunction],
) -> std::collections::BTreeSet<String> {
    let mut probes = functions
        .iter()
        .filter(|function| function.direct_probe)
        .map(|function| function.name.clone())
        .collect::<std::collections::BTreeSet<_>>();
    loop {
        let previous_len = probes.len();
        let discovered = functions
            .iter()
            .filter(|function| function.calls.iter().any(|called| probes.contains(called)))
            .map(|function| function.name.clone())
            .collect::<Vec<_>>();
        probes.extend(discovered);
        if probes.len() == previous_len {
            return probes;
        }
    }
}

#[derive(Clone)]
struct GpuProbeFunction {
    name: String,
    is_test: bool,
    direct_probe: bool,
    calls: std::collections::BTreeSet<String>,
}

struct GpuProbeTestVisitor {
    functions: Vec<GpuProbeFunction>,
}

impl<'ast> syn::visit::Visit<'ast> for GpuProbeTestVisitor {
    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        let mut calls = GpuProbeCallVisitor::default();
        syn::visit::Visit::visit_block(&mut calls, &function.block);
        self.functions.push(GpuProbeFunction {
            name: function.sig.ident.to_string(),
            is_test: function
                .attrs
                .iter()
                .any(|attribute| attribute.path().is_ident("test")),
            direct_probe: calls.direct_probe,
            calls: calls.calls,
        });
        syn::visit::visit_item_fn(self, function);
    }
}

#[derive(Default)]
struct GpuProbeCallVisitor {
    direct_probe: bool,
    calls: std::collections::BTreeSet<String>,
}

impl<'ast> syn::visit::Visit<'ast> for GpuProbeCallVisitor {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            if let Some(segment) = path.path.segments.last() {
                let called = segment.ident.to_string();
                self.direct_probe |= matches!(
                    called.as_str(),
                    "try_init_gpu"
                        | "linked_gpu"
                        | "shared_test_gpu"
                        | "gpu_or_skip"
                        | "gpu_action_or_skip"
                        | "gpu_probe_or_skip"
                        | "gpu_ready_or_skip"
                        | "skip_if_no_gpu"
                );
                self.calls.insert(called);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.direct_probe |= matches!(
            call.method.to_string().as_str(),
            "get_or_probe" | "enumerate_adapters" | "gpu_ready"
        );
        syn::visit::visit_expr_method_call(self, call);
    }

    // `syn` keeps macro arguments as tokens, so `assert!(renderer.gpu_ready())`
    // reaches neither method above unless the arguments are parsed here.
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        if let Ok(arguments) = mac.parse_body_with(parser) {
            for argument in &arguments {
                syn::visit::Visit::visit_expr(self, argument);
            }
        }
    }
}
