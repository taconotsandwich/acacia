struct GpuGateExpectation {
    id: &'static str,
    target: CargoTestTarget,
}

const NEW_GPU_GATE_EXPECTATIONS: &[GpuGateExpectation] = &[
    GpuGateExpectation {
        id: "gpu.phase-gate",
        target: CargoTestTarget::IntegrationTest("gpu_phase_gate"),
    },
    GpuGateExpectation {
        id: "gpu.stress",
        target: CargoTestTarget::IntegrationTest("gpu_stress"),
    },
    GpuGateExpectation {
        id: "gpu.render-allocator",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.render-execute",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.render-phase-gate",
        target: CargoTestTarget::IntegrationTest("render_graph_phase_gate"),
    },
    GpuGateExpectation {
        id: "gpu.render-timestamps",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.wgpu-timestamps",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.vfx-buffer-pool",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.cloth-mesh-output",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.shader-variant-cache",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.tilemap-frame-upload",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.downlevel-storage-buffer-contract",
        target: CargoTestTarget::IntegrationTest("downlevel_storage_buffers"),
    },
    GpuGateExpectation {
        id: "gpu.render2d-frame",
        target: CargoTestTarget::IntegrationTest("render2d_frame"),
    },
    GpuGateExpectation {
        id: "gpu.render3d-bindings",
        target: CargoTestTarget::IntegrationTest("render3d_bindings"),
    },
    GpuGateExpectation {
        id: "gpu.ui-pixels",
        target: CargoTestTarget::IntegrationTest("ui_pixels"),
    },
    GpuGateExpectation {
        id: "gpu.ui-layer-graph",
        target: CargoTestTarget::IntegrationTest("layer_graph"),
    },
    GpuGateExpectation {
        id: "gpu.window-frame-capture",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.ordered-backend-recording",
        target: CargoTestTarget::IntegrationTest("ordered_backend_recording"),
    },
    GpuGateExpectation {
        id: "gpu.acacia-gpu-library",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.animation-morph-target",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.material-light-upload",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.material-lod-mesh",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.material-instance-upload-dedup",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.material-unlit-vertex-override",
        target: CargoTestTarget::Lib,
    },
    GpuGateExpectation {
        id: "gpu.light2d-plugin",
        target: CargoTestTarget::IntegrationTest("plugin"),
    },
    GpuGateExpectation {
        id: "gpu.shell-model-thumbnails",
        target: CargoTestTarget::Bin("acacia-editor-shell"),
    },
    GpuGateExpectation {
        id: "gpu.scripting-ffi-readback",
        target: CargoTestTarget::Lib,
    },
];

fn required_gpu_target(step: &Step) -> &LibtestTarget {
    let EvidencePolicy::RequiredCapability(required) = &step.evidence_policy else {
        panic!(
            "{} must require an explicit GPU capability",
            step.id.as_str()
        );
    };
    assert_eq!(
        required.capability,
        RequiredCapabilityKind::GpuAdapter,
        "{}",
        step.id.as_str()
    );
    let EvidencePolicy::LibtestTarget(target) = required.oracle.as_ref() else {
        panic!("{} must qualify libtest output", step.id.as_str());
    };
    target
}

fn new_gpu_gate_steps() -> Vec<Step> {
    let mut steps = gpu_suite_steps();
    steps.extend(gpu_inventory_steps());
    steps
}

#[test]
fn gpu_gate_groups_have_stable_machine_identities() {
    let suite_ids = gpu_suite_steps()
        .iter()
        .map(|step| step.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        suite_ids,
        vec![
            "gpu.phase-gate",
            "gpu.stress",
            "gpu.render-allocator",
            "gpu.render-execute",
            "gpu.render-phase-gate",
            "gpu.render-timestamps",
            "gpu.wgpu-timestamps",
            "gpu.vfx-buffer-pool",
            "gpu.cloth-mesh-output",
            "gpu.shader-variant-cache",
            "gpu.tilemap-frame-upload",
            "gpu.downlevel-storage-buffer-contract",
            "gpu.render2d-frame",
            "gpu.render3d-bindings",
            "gpu.ui-pixels",
            "gpu.ui-layer-graph",
            "gpu.window-frame-capture",
        ]
    );
    let inventory_ids = gpu_inventory_steps()
        .iter()
        .map(|step| step.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        inventory_ids,
        vec![
            "gpu.ordered-backend-recording",
            "gpu.acacia-gpu-library",
            "gpu.animation-morph-target",
            "gpu.material-light-upload",
            "gpu.material-lod-mesh",
            "gpu.material-instance-upload-dedup",
            "gpu.material-unlit-vertex-override",
            "gpu.light2d-plugin",
            "gpu.shell-model-thumbnails",
            "gpu.scripting-ffi-readback",
        ]
    );
}

#[test]
fn every_gpu_step_is_required_parallel_uncached_and_target_bound() {
    for step in gpu_steps().into_iter().filter(is_gpu_gate) {
        let target = required_gpu_target(&step);
        assert!(
            step.env.contains(&("ACACIA_REQUIRE_GPU", "1")),
            "{} can silently skip without required-GPU mode",
            step.id.as_str()
        );
        assert!(
            step.env.contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware")),
            "{} does not require a hardware adapter",
            step.id.as_str()
        );
        assert!(
            !step.env.iter().any(|(key, _)| *key == "RUST_TEST_THREADS"),
            "{} caps libtest worker concurrency",
            step.id.as_str()
        );
        assert!(
            !step.args.contains(&"--test-threads=1"),
            "{} serializes its libtest target",
            step.id.as_str()
        );
        assert!(
            step.scheduling_resources().contains(&StepResource::Gpu),
            "{} can run beside another step on the same adapter",
            step.id.as_str()
        );
        assert!(
            step.no_cache,
            "{} must not cache GPU evidence",
            step.id.as_str()
        );
        assert_eq!(
            target.required_suites.len(),
            1,
            "{} must bind one Cargo target",
            step.id.as_str()
        );
        let suite = &target.required_suites[0];
        assert_eq!(target.packages, vec![suite.package], "{}", step.id.as_str());
        assert_ne!(
            suite.target,
            CargoTestTarget::Default,
            "{} has an inexact Cargo target",
            step.id.as_str()
        );
        assert!(suite.applies_to_current_host(), "{}", step.id.as_str());
    }
}

#[test]
fn software_tier_reuses_the_gpu_catalog_with_a_strict_adapter_policy() {
    let hardware = gpu_steps();
    let software = gpu_software_steps();
    assert_eq!(hardware.len(), software.len());

    for (hardware, software) in hardware.iter().zip(&software) {
        let mut expected = hardware.clone();
        if !is_gpu_gate(hardware) {
            assert_eq!(&expected, software, "{}", hardware.id.as_str());
            continue;
        }
        expected
            .env
            .iter_mut()
            .find(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
            .unwrap()
            .1 = "software";
        expected.env.push(("LP_NUM_THREADS", "0"));
        assert_eq!(&expected, software, "{}", hardware.id.as_str());
    }
    assert_eq!(VerifyTier::GpuSoftware.steps(), software);
}

#[test]
fn linux_tier_runs_the_gpu_catalog_on_a_software_adapter() {
    let linux = linux_steps();
    for step in gpu_software_steps() {
        assert!(
            linux.contains(&step),
            "linux steps must include the software GPU step {}",
            step.id.as_str()
        );
    }
    assert!(
        linux
            .iter()
            .filter(|step| step.id.as_str().starts_with("gpu."))
            .all(|step| { !step.env.contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware")) }),
        "linux GPU steps must not require a hardware adapter"
    );
}

#[test]
fn mac_and_all_tiers_run_the_gpu_catalog_on_a_hardware_adapter() {
    let hardware = gpu_steps();
    for (tier, steps) in [("mac", mac_steps()), ("all", all_steps())] {
        for step in &hardware {
            assert!(
                steps.contains(step),
                "{tier} steps must include the hardware GPU step {}",
                step.id.as_str()
            );
        }
        assert!(
            steps
                .iter()
                .filter(|step| step.id.as_str().starts_with("gpu."))
                .all(|step| { !step.env.contains(&("ACACIA_GPU_TEST_ADAPTER", "software")) }),
            "{tier} GPU steps must not require a software adapter"
        );
    }
}

#[test]
fn no_step_outside_the_gpu_catalog_requests_a_software_adapter() {
    for (tier, steps) in [
        ("mac", mac_steps()),
        ("linux", linux_steps()),
        ("all", all_steps()),
    ] {
        for step in steps
            .iter()
            .filter(|step| !step.id.as_str().starts_with("gpu."))
        {
            assert!(
                !step.env.contains(&("ACACIA_GPU_TEST_ADAPTER", "software")),
                "{tier} step {} requests a software adapter outside the GPU catalog",
                step.id.as_str()
            );
        }
    }
}

#[test]
fn new_gpu_gates_pin_exact_targets() {
    let steps = new_gpu_gate_steps();
    assert_eq!(steps.len(), NEW_GPU_GATE_EXPECTATIONS.len());
    for expected in NEW_GPU_GATE_EXPECTATIONS {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == expected.id)
            .unwrap_or_else(|| panic!("missing required GPU gate {}", expected.id));
        let target = required_gpu_target(step);
        let suite = &target.required_suites[0];
        assert_eq!(suite.target, expected.target, "{}", expected.id);
        assert!(
            step.configuration_error().is_none(),
            "{} has an invalid exact-evidence command: {:?}",
            expected.id,
            step.evidence_policy
        );
    }
}

#[test]
fn tilemap_gpu_gate_uses_the_owning_module_filter() {
    let step = gpu_suite_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "gpu.tilemap-frame-upload")
        .expect("GPU tier must execute the tilemap upload suite");
    let target = required_gpu_target(&step);
    assert_eq!(target.selection.filter, Some("gpu_frame::tests::"));
    assert!(!step.args.contains(&"frame_prep"));
    assert!(!step.args.contains(&"visible_range"));
}

#[test]
fn shell_model_thumbnail_gate_selects_its_complete_package_closure() {
    let step = gpu_inventory_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "gpu.shell-model-thumbnails")
        .expect("GPU tier must execute the editor shell model-thumbnail contracts");
    let feature_index = step
        .args
        .iter()
        .position(|argument| *argument == "--features")
        .expect("model-thumbnail gate must select its editor package features");
    assert_eq!(
        step.args[feature_index + 1],
        "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video"
    );
}

#[test]
fn shell_viewport_model_link_has_the_editor_shell_timeout() {
    let steps = gpu_shell_steps();
    assert_eq!(steps.len(), 4);
    let step = steps
        .iter()
        .find(|step| step.id.as_str() == "gpu.shell-viewport-model")
        .expect("the gpu shell tier gates the editor-shell viewport model");
    // Matches the fast-tier editor-shell budget: both link the same test
    // binary, and both absorb scheduling jitter when the tier runs steps
    // concurrently on a software adapter.
    assert_eq!(step.timeout, Duration::from_secs(1_800));
    assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    let EvidencePolicy::RequiredCapability(required) = &step.evidence_policy else {
        panic!("shell viewport model must require a GPU adapter");
    };
    let EvidencePolicy::LibtestTarget(target) = required.oracle.as_ref() else {
        panic!("shell viewport model must qualify exact libtest output");
    };
    assert!(target.required_suites[0]
        .expectations
        .macos_aarch64
        .is_some());
}

#[test]
fn heavy_and_ui_steps_use_cargo_with_explicit_timeouts() {
    for step in gpu_steps()
        .into_iter()
        .chain(replay_steps())
        .chain(ui_doc_steps())
        .chain(input_steps())
        .chain(viewport_steps())
        .chain(tilemap_steps())
        .chain(ui_linux_steps())
        .chain(ui_mac_steps())
        .chain(dogfood_steps())
        .chain(dogfood_runtime_steps())
        .chain(release_steps())
    {
        assert_eq!(step.program, "cargo");
        assert!(step.timeout >= Duration::from_secs(60), "{}", step.name);
    }
}

#[test]
fn gpu_subtiers_match_combined_gpu_tier() {
    assert_eq!(gpu_runtime_steps().len(), 1);
    assert_eq!(gpu_readback_steps().len(), 3);
    assert_eq!(gpu_shell_steps().len(), 4);

    let expected = [
        gpu_runtime_steps(),
        gpu_readback_steps(),
        gpu_suite_steps(),
        gpu_inventory_steps(),
        gpu_shell_steps(),
        project_test_steps()
            .into_iter()
            .filter(is_gpu_gate)
            .collect(),
    ]
    .concat();
    let combined = gpu_steps();
    assert_eq!(combined, expected);
    for id in [
        "gpu.runtime-offscreen-render",
        "gpu.ordered-compute-readback",
        "gpu.downlevel-storage-buffer-contract",
    ] {
        let step = combined
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing GPU step {id}"));
        assert!(!step.args.contains(&"--ignored"), "{id}");
        assert!(!required_gpu_target(step).selection.ignored_only, "{id}");
    }
    let data_path = gpu_readback_steps()
        .into_iter()
        .find(|step| step.name == "GPU ordered compute-copy-readback contract")
        .expect("GPU readback tier must exercise the ordered data path");
    assert!(data_path.args.contains(&"--exact"));
    assert!(!data_path.args.contains(&"--test-threads=1"));
    assert!(data_path.no_cache);
    let video_presentation = gpu_readback_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "gpu.video-presentation")
        .expect("GPU readback tier must exercise decoded video presentation");
    assert!(video_presentation.args.contains(&"--nocapture"));
    assert_eq!(
        video_presentation.workspace_env,
        vec![(
            "ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR",
            "target/acacia-dev/video-presentation-readback",
        )]
    );
    assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
    assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
    assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
}
