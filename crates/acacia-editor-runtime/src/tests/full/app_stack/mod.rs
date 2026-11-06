use super::*;

#[test]
fn native_play_app_advances_the_script_clock_without_a_managed_host() {
    use acacia_scripting_core::time::{TimeResource, install_script_time};

    let mut app = build_physics_app();
    install_script_time(&mut app);
    app.update();
    app.update();

    let time = app.world.resource::<TimeResource>();
    assert_eq!(time.frame_count, 2);
    assert!(time.delta_time > 0.0);
    assert!(time.elapsed > 0.0);
    drop(time);
    app.shutdown().unwrap();
}

/// The offscreen device runs the target's native backend or wgpu, whichever
/// the editor was launched on, so every shader the render app bakes must
/// carry both.
#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn the_baked_render_library_holds_every_backend_the_editor_can_open() {
    let native = acacia_gpu::linked_backend(acacia_gpu::GraphicsBackendPreference::Native)
        .expect("the target links its native backend");
    let library = acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
        "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
    )))
    .expect("the editor runtime library is a valid baked artifact");

    assert!(!library.is_empty(), "the render app bakes its shaders");
    for (name, id) in [
        (native.name.as_str(), native.id),
        ("wgpu", acacia_gpu::BackendId::WGPU),
    ] {
        let missing: Vec<_> = library
            .iter()
            .filter(|(_, package)| package.artifact(id).is_none())
            .map(|(key, _)| key.shader.as_str())
            .collect();
        assert!(
            missing.is_empty(),
            "{} of {} baked render shaders have no {name} artifact, starting with {:?}",
            missing.len(),
            library.len(),
            &missing[..missing.len().min(3)]
        );
    }
}

#[test]
fn rejects_a_staged_non_editor_managed_engine() {
    let temp = tempfile::tempdir().expect("create scripts fixture");
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        managed_engine_test_fixture::managed_pe_fixture(
            "Acacia.Engine",
            Some(("Acacia.Engine", "RuntimeBridge")),
        ),
    )
    .expect("write non-editor engine fixture");

    let error = check_editor_managed_engine(temp.path())
        .expect_err("a non-editor engine assembly must not reach CoreCLR hosting");

    assert!(error.contains("Acacia.Engine.ReloadBridge"), "{error}");
    assert!(error.contains("-p:AcaciaEditor=true"), "{error}");
    assert!(!error.contains("not found"), "{error}");
}

#[test]
fn accepts_a_staged_editor_managed_engine() {
    let temp = tempfile::tempdir().expect("create scripts fixture");
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .expect("write editor engine fixture");

    assert!(check_editor_managed_engine(temp.path()).is_ok());
}

#[test]
fn leaves_an_absent_managed_engine_to_the_play_loader() {
    let temp = tempfile::tempdir().expect("create scripts fixture");

    assert!(check_editor_managed_engine(temp.path()).is_ok());
}
