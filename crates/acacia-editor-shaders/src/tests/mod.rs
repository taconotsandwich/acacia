use super::*;

/// The viewports and the play backend render on the device the editor
/// presents with. The editor opens it on the target's native backend or on
/// wgpu, whichever its user picked at launch, so every shader the editor
/// bakes must carry both.
#[test]
fn the_baked_editor_library_holds_every_backend_the_editor_can_open() {
    let native = acacia_gpu::linked_backend(acacia_gpu::GraphicsBackendPreference::Native)
        .expect("the target links its native backend");
    let library = editor_shader_library();

    assert!(!library.is_empty(), "the editor bakes its shaders");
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
            "{} of {} baked editor shaders have no {name} artifact, starting with {:?}",
            missing.len(),
            library.len(),
            &missing[..missing.len().min(3)]
        );
    }
}
