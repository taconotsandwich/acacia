const GPU_PROBE_TEST_SOURCE_INVENTORY: &[&str] = &[
    "crates/acacia-animation3d/src/tests/systems/render_targets.rs",
    "crates/acacia-cloth/src/tests/mesh_output/mod.rs",
    "crates/acacia-editor-runtime/tests/render_frame.rs",
    "crates/acacia-editor-runtime/tests/render_frame/activity.rs",
    "crates/acacia-editor-runtime/tests/render_frame/imported_fbx.rs",
    "crates/acacia-editor-shell/src/tests/app/background_work/model_thumbnails/mod.rs",
    "crates/acacia-editor-host/src/tests/viewport/navigation_overlay_tests/mod.rs",
    "crates/acacia-editor-shell/src/tests/viewport/presentation_tests/mod.rs",
    "crates/acacia-editor-host/src/tests/viewport/world_loading/canonical_fragment_tests/mod.rs",
    "crates/acacia-editor-host/src/tests/viewport_world/app/mod.rs",
    "crates/acacia-editor-shell/tests/integration/main.rs",
    "crates/acacia-editor-shell/tests/integration/photometric_exposure.rs",
    "crates/acacia-editor-shell/tests/integration/play_overlay.rs",
    "crates/acacia-gpu-test-support/tests/integration/main.rs",
    "crates/acacia-gpu/src/tests/bind_group_store/mod.rs",
    "crates/acacia-gpu/src/tests/buffer_pool/mod.rs",
    "crates/acacia-gpu/src/tests/buffer_store/mod.rs",
    "crates/acacia-gpu/src/tests/compute_buffer/mod.rs",
    "crates/acacia-gpu/src/tests/compute_shader/dispatch.rs",
    "crates/acacia-gpu/src/tests/compute_shader/registry.rs",
    "crates/acacia-gpu/src/tests/frame_upload_batch/mod.rs",
    "crates/acacia-gpu/src/tests/plugin/mod.rs",
    "crates/acacia-gpu/src/tests/render_texture/mod.rs",
    "crates/acacia-gpu/src/tests/runtime_texture/mod.rs",
    "crates/acacia-gpu/src/tests/sampler_cache/mod.rs",
    "crates/acacia-gpu/src/tests/texture_pool/mod.rs",
    "crates/acacia-gpu/src/tests/texture_store/mod.rs",
    "crates/acacia-gpu/tests/integration/gpu_phase_gate.rs",
    "crates/acacia-gpu/tests/integration/gpu_stress.rs",
    "crates/acacia-gpu/tests/integration/ordered_backend_recording.rs",
    "crates/acacia-gpu/tests/integration/texture_readback.rs",
    "crates/acacia-light2d/tests/integration/plugin.rs",
    "crates/acacia-material/src/tests/gpu_driven_unlit/live/mod.rs",
    "crates/acacia-material/src/tests/instance_gpu_buffer/mod.rs",
    "crates/acacia-material/src/tests/lit_plugin/mod.rs",
    "crates/acacia-material/src/tests/systems/mod.rs",
    "crates/acacia-render/src/tests/allocator/mod.rs",
    "crates/acacia-render/src/tests/execute/mod.rs",
    "crates/acacia-render/src/tests/gpu_profiler/native.rs",
    "crates/acacia-render/tests/integration/render_graph_phase_gate.rs",
    "crates/acacia-render/tests/integration/render_graph_phase_gate/part_2.rs",
    "crates/acacia-rhi-wgpu/src/tests/headless_tests/mod.rs",
    "crates/acacia-rhi-wgpu/src/tests/timestamps/mod.rs",
    "crates/acacia-scripting-ffi/src/tests/ffi/compute/mod.rs",
    "crates/acacia-shader-aot/tests/integration/render2d_frame.rs",
    "crates/acacia-shader-aot/tests/integration/render3d_bindings.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/atlas_growth.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/backdrop.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_scale.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/colors.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/gallery.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_alpha.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/resize.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/world_entries.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/world_text.rs",
    "crates/acacia-shader/src/tests/variant_cache/mod.rs",
    "crates/acacia-tilemap/src/tests/gpu_frame/mod.rs",
    "crates/acacia-ui-paint/tests/integration/layer_graph.rs",
    "crates/acacia-vfx/src/tests/gpu/buffers/mod.rs",
    "crates/acacia-winit/src/tests/capture/mod.rs",
];

const MAC_GPU_SOURCE_BINDINGS: &[(&str, &str)] = &[
    ("crates/acacia-animation3d/src/tests/systems/render_targets.rs", "gpu.animation-morph-target"),
    ("crates/acacia-cloth/src/tests/mesh_output/mod.rs", "gpu.cloth-mesh-output"),
    ("crates/acacia-editor-runtime/tests/render_frame.rs", "gpu.runtime-offscreen-render"),
    ("crates/acacia-editor-runtime/tests/render_frame/activity.rs", "gpu.runtime-offscreen-render"),
    ("crates/acacia-editor-runtime/tests/render_frame/imported_fbx.rs", "gpu.runtime-offscreen-render"),
    ("crates/acacia-editor-shell/src/tests/app/background_work/model_thumbnails/mod.rs", "gpu.shell-model-thumbnails"),
    ("crates/acacia-editor-host/src/tests/viewport/navigation_overlay_tests/mod.rs", "gpu.host-viewport-model"),
    ("crates/acacia-editor-shell/src/tests/viewport/presentation_tests/mod.rs", "gpu.shell-viewport-presentation"),
    ("crates/acacia-editor-host/src/tests/viewport/world_loading/canonical_fragment_tests/mod.rs", "gpu.host-viewport-model"),
    ("crates/acacia-editor-host/src/tests/viewport_world/app/mod.rs", "gpu.host-viewport-model"),
    ("crates/acacia-editor-shell/tests/integration/main.rs", "gpu.shell-viewport-model"),
    ("crates/acacia-editor-shell/tests/integration/photometric_exposure.rs", "gpu.shell-viewport-model"),
    ("crates/acacia-editor-shell/tests/integration/play_overlay.rs", "gpu.shell-viewport-model"),
    ("crates/acacia-gpu-test-support/tests/integration/main.rs", "gpu.downlevel-storage-buffer-contract"),
    ("crates/acacia-gpu/src/tests/bind_group_store/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/buffer_pool/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/buffer_store/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/compute_buffer/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/compute_shader/dispatch.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/compute_shader/registry.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/frame_upload_batch/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/plugin/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/render_texture/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/runtime_texture/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/sampler_cache/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/texture_pool/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/src/tests/texture_store/mod.rs", "gpu.acacia-gpu-library"),
    ("crates/acacia-gpu/tests/integration/gpu_phase_gate.rs", "gpu.phase-gate"),
    ("crates/acacia-gpu/tests/integration/gpu_stress.rs", "gpu.stress"),
    ("crates/acacia-gpu/tests/integration/ordered_backend_recording.rs", "gpu.ordered-backend-recording"),
    ("crates/acacia-gpu/tests/integration/texture_readback.rs", "gpu.texture-readback"),
    ("crates/acacia-light2d/tests/integration/plugin.rs", "gpu.light2d-plugin"),
    ("crates/acacia-material/src/tests/gpu_driven_unlit/live/mod.rs", "gpu.material-unlit-vertex-override"),
    ("crates/acacia-material/src/tests/instance_gpu_buffer/mod.rs", "gpu.material-instance-upload-dedup"),
    ("crates/acacia-material/src/tests/lit_plugin/mod.rs", "gpu.material-light-upload"),
    ("crates/acacia-material/src/tests/systems/mod.rs", "gpu.material-lod-mesh"),
    ("crates/acacia-render/src/tests/allocator/mod.rs", "gpu.render-allocator"),
    ("crates/acacia-render/src/tests/execute/mod.rs", "gpu.render-execute"),
    ("crates/acacia-render/src/tests/gpu_profiler/native.rs", "gpu.render-timestamps"),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate.rs", "gpu.render-phase-gate"),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate/part_2.rs", "gpu.render-phase-gate"),
    ("crates/acacia-rhi-wgpu/src/tests/headless_tests/mod.rs", "gpu.ordered-compute-readback"),
    ("crates/acacia-rhi-wgpu/src/tests/timestamps/mod.rs", "gpu.wgpu-timestamps"),
    ("crates/acacia-scripting-ffi/src/tests/ffi/compute/mod.rs", "gpu.scripting-ffi-readback"),
    ("crates/acacia-shader-aot/tests/integration/render2d_frame.rs", "gpu.render2d-frame"),
    ("crates/acacia-shader-aot/tests/integration/render3d_bindings.rs", "gpu.render3d-bindings"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/atlas_growth.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/backdrop.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_scale.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/colors.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/gallery.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_alpha.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/resize.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/world_entries.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/world_text.rs", "gpu.ui-pixels"),
    ("crates/acacia-shader/src/tests/variant_cache/mod.rs", "gpu.shader-variant-cache"),
    ("crates/acacia-tilemap/src/tests/gpu_frame/mod.rs", "gpu.tilemap-frame-upload"),
    ("crates/acacia-ui-paint/tests/integration/layer_graph.rs", "gpu.ui-layer-graph"),
    ("crates/acacia-vfx/src/tests/gpu/buffers/mod.rs", "gpu.vfx-buffer-pool"),
    ("crates/acacia-winit/src/tests/capture/mod.rs", "gpu.window-frame-capture"),
];

#[test]
fn gpu_probe_test_source_inventory_is_derived_and_exact() {
    let root = gpu_workspace_root();
    let mut rust_sources = Vec::new();
    collect_rust_sources(&root.join("crates"), &mut rust_sources);
    let companions = redirect_companions(&rust_sources);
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
    let dispositions = MAC_GPU_SOURCE_BINDINGS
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
        "every discovered GPU source needs exactly one required mac-gate step"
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
    for (source, id) in MAC_GPU_SOURCE_BINDINGS {
        let step = steps
            .iter()
            .find(|step| step.id == *id)
            .unwrap_or_else(|| panic!("{source} maps to missing GPU step {id}"));
        let package = source
            .split('/')
            .nth(1)
            .expect("GPU source paths begin with crates/<package>");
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
            let reached = match part {
                // The root's tests are not modeled: no filter, or a filter
                // without a module path, may select one.
                BinaryPart::Root => {
                    selection.filters.is_empty()
                        || selection
                            .filters
                            .iter()
                            .any(|filter| !filter.contains("::"))
                }
                BinaryPart::Module(module) => {
                    let metadata = inventory
                        .packages
                        .get(package)
                        .expect("a GPU step's package is in the Cargo inventory");
                    let enabled = crate::cargo_selection::enabled_features(
                        package,
                        metadata,
                        &selection.cargo,
                    )
                    .expect("a classified cargo test command's features resolve");
                    let gated = metadata
                        .targets
                        .iter()
                        .find(|target| target.name == "integration")
                        .and_then(|target| target.module_feature_gates.get(module));
                    let prefix = format!("{module}::");
                    // The tests of an ungated module are not modeled: no
                    // filter, or a filter that names the module, selects them.
                    gated.map_or_else(
                        || {
                            selection.filters.is_empty()
                                || selection
                                    .filters
                                    .iter()
                                    .any(|filter| filter.starts_with(&prefix))
                        },
                        |gated| {
                            gated.predicate.matches(&enabled)
                                && gated.tests.iter().any(|test| {
                                    crate::cargo_selection::runs_test(&selection, &enabled, test)
                                })
                        },
                    )
                }
            };
            assert!(
                reached,
                "{source} maps to {id}, which runs none of its tests"
            );
        }
        assert!(gpu_host_gate_holds(step), "{source} maps to {id}");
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

/// Whether a step's host gate admits the current host.
fn gpu_host_gate_holds(step: &crate::step_catalog::CatalogStep) -> bool {
    match step.host.as_deref() {
        None => true,
        Some("unix-desktop") => cfg!(any(target_os = "macos", target_os = "linux")),
        Some("macos-aarch64") => cfg!(all(target_os = "macos", target_arch = "aarch64")),
        Some("linux-x86_64") => cfg!(all(target_os = "linux", target_arch = "x86_64")),
        Some(host) => panic!("{} names unknown host `{host}`", step.id),
    }
}

fn gpu_workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn collect_rust_sources(directory: &std::path::Path, output: &mut Vec<std::path::PathBuf>) {
    let mut entries = std::fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|error| panic!("read entry under {}: {error}", directory.display()));
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let file_type = entry
            .file_type()
            .unwrap_or_else(|error| panic!("inspect {}: {error}", path.display()));
        if file_type.is_dir() {
            collect_rust_sources(&path, output);
        } else if file_type.is_file() && path.extension() == Some(std::ffi::OsStr::new("rs")) {
            output.push(path);
        }
    }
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
// `src/tests/`. Probe propagation is per file, so pair the halves back up before propagating.
fn redirect_companions(sources: &[std::path::PathBuf]) -> RedirectCompanions {
    let mut companions = RedirectCompanions::new();
    for source in sources {
        for target in redirected_module_files(source) {
            companions
                .entry(source.clone())
                .or_default()
                .insert(target.clone());
            companions.entry(target).or_default().insert(source.clone());
        }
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

fn redirected_module_files(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(source) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    if !source.contains("#[path") {
        return Vec::new();
    }
    let Ok(syntax) = syn::parse_file(&source) else {
        return Vec::new();
    };
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new(""));
    let mut targets = Vec::new();
    collect_redirected_module_files(parent, &syntax.items, &mut targets);
    targets
}

fn collect_redirected_module_files(
    parent: &std::path::Path,
    items: &[syn::Item],
    targets: &mut Vec<std::path::PathBuf>,
) {
    for item in items {
        let syn::Item::Mod(item_mod) = item else {
            continue;
        };
        if let Some((_, nested)) = item_mod.content.as_ref() {
            collect_redirected_module_files(parent, nested, targets);
            continue;
        }
        let Some(relative) = item_mod.attrs.iter().find_map(module_path_attribute) else {
            continue;
        };
        let target = normalize_module_path(parent.join(relative));
        if target.is_file() {
            targets.push(target);
        }
    }
}

fn module_path_attribute(attribute: &syn::Attribute) -> Option<String> {
    if !attribute.path().is_ident("path") {
        return None;
    }
    let syn::Meta::NameValue(value) = &attribute.meta else {
        return None;
    };
    let syn::Expr::Lit(expression) = &value.value else {
        return None;
    };
    let syn::Lit::Str(literal) = &expression.lit else {
        return None;
    };
    Some(literal.value())
}

fn normalize_module_path(path: std::path::PathBuf) -> std::path::PathBuf {
    let mut normalized = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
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
}
