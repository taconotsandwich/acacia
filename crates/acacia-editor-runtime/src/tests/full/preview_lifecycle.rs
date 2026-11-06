use super::*;

/// A world holding the renderer components and the material store the
/// placeholders write into.
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn preview_world() -> acacia_ecs::World {
    let mut world = acacia_ecs::World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<acacia_render3d::SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(MaterialStore::new());
    world
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn unresolved_renderers_get_preview_placeholder_geometry() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );

    super::render_preview::inject_placeholder_geometry(&mut world);

    let filter = world
        .get_component::<MeshFilter3D>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(filter.mesh.get().is_some());
    let store = world
        .get_resource::<MaterialStore>()
        .expect("the world has a material store");
    assert!(store.contains(material));
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn unresolved_skinned_renderers_lose_the_skinned_marker() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    world.add_component(entity, acacia_render3d::SkinnedMeshRenderer3D::default());

    super::render_preview::inject_placeholder_geometry(&mut world);

    // Draw-list collection sends anything carrying `SkinnedMeshRenderer3D` down
    // the skinned path only, and that path drops the entity unless the skin's
    // influences match the mesh vertex for vertex. The placeholder cube never
    // will, so leaving the marker on would make the entity vanish instead of
    // standing in.
    assert!(
        world
            .get_component::<acacia_render3d::SkinnedMeshRenderer3D>(entity)
            .is_none()
    );
    let filter = world
        .get_component::<MeshFilter3D>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(filter.mesh.get().is_some());
}

#[test]
fn double_enter_and_inactive_calls_error() {
    let project = physics_project();
    let world = falling_body_world(5.0);
    let mut backend = RuntimePlayBackend::new();

    // step/snapshot before enter are errors.
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));

    backend.enter(&world, project.path()).unwrap();
    assert!(matches!(
        backend.enter(&world, project.path()),
        Err(PlayError::AlreadyActive)
    ));

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let shutdown_calls = shutdown_calls.clone();
        backend
            .session
            .as_mut()
            .expect("session remains active")
            .app
            .add_shutdown_hook("double-exit-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }
    backend.exit().unwrap();
    backend.exit().unwrap();
    assert!(!backend.is_active());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
}
