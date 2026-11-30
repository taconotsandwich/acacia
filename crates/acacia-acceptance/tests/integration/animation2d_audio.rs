//! The managed component wrappers of scripted editor Play see the 2D
//! components of the animation and audio packages.

use acacia_core::AssetId;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::create_node;

#[test]
fn project_2d_engine_packages_expose_managed_component_probes() {
    crate::initialize_editor_registry();
    const ANIMATOR_2D_KIND: u32 = 36;
    const TRANSFORM_2D_KIND: u32 = 53;
    const AUDIO_SOURCE_2D_KIND: u32 = 54;

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-animation2d\", \"acacia-audio\", \"acacia-animation3d\"]\n",
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        project.path(),
        &[
            "acacia-animation2d",
            "acacia-rendering2d",
            "acacia-audio",
            "acacia-animation3d",
        ],
    )
    .unwrap();

    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D2);
    app.world.assign_id(entity);
    app.world
        .add_component(entity, acacia_audio::AudioSource2D::default());
    app.world.add_component(
        entity,
        acacia_animation2d::Animator2D::new(acacia_loader::Handle::<
            acacia_animation2d::SpriteAnimationClip,
        >::new(AssetId::new())),
    );

    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            TRANSFORM_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose Transform2D to managed component wrappers"
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            ANIMATOR_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose Animator2D to managed component wrappers"
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            AUDIO_SOURCE_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose AudioSource2D to managed component wrappers"
    );
}
