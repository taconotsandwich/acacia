use super::*;
use crate::ibl_build::IblBuildState;
use acacia_core::AssetId;
use acacia_image::ImageFormat;

fn rgba_face(width: u32, height: u32) -> Texture {
    Texture {
        width,
        height,
        format: ImageFormat::Rgba8,
        data: vec![0u8; (width * height * 4) as usize],
        mips: Vec::new(),
    }
}

#[test]
fn validate_accepts_matching_square_faces() {
    let faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    let refs: Vec<&Texture> = faces.iter().collect();
    assert!(validate_cubemap_faces(&refs).is_ok());
}

#[test]
fn validate_rejects_non_square_face() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[2] = rgba_face(4, 8);
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("must be square"), "{err}");
}

#[test]
fn validate_rejects_size_mismatch() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[5] = rgba_face(8, 8);
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("all faces must match"), "{err}");
}

#[test]
fn validate_rejects_format_mismatch() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[1].format = ImageFormat::Bc7;
    faces[1].data = vec![0u8; 16];
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("format"), "{err}");
}

#[test]
fn validate_rejects_complete_images_with_too_many_mips() {
    let mut face = rgba_face(1, 1);
    face.mips.push(acacia_image::ImageMip {
        width: 1,
        height: 1,
        data: vec![0; 4],
    });
    assert!(face.is_data_complete());
    let error = validate_cubemap_faces(&[&face; 6]).unwrap_err();
    assert!(error.contains("more mips"), "{error}");
}

fn sky(luminance: f32) -> SkyCubemapSource {
    SkyCubemapSource {
        faces: std::array::from_fn(|i| AssetId::from_stable_name(&format!("test://sky/face{i}"))),
        luminance,
        rotation: 0.0,
    }
}

fn skybox_enabled(world: &World) -> bool {
    world
        .get_resource::<Skybox>()
        .is_some_and(|skybox| skybox.enabled)
}

#[test]
fn the_authored_sky_drives_change_detection() {
    assert_eq!(sky(1.0), sky(1.0));
    assert_ne!(sky(1.0), sky(2.0));
    let mut turned = sky(1.0);
    turned.faces.swap(0, 1);
    assert_ne!(sky(1.0), turned);
}

#[test]
fn a_scene_that_stops_authoring_its_sky_tears_the_skybox_down() {
    for authored in [Some(AuthoredSkyCubemap(None)), None] {
        let mut world = World::new();
        world.insert_resource(SkyboxLoadState {
            pending: None,
            applied_for: Some(sky(1.0)),
            built_cubemap: None,
            ..Default::default()
        });
        if let Some(authored) = authored {
            world.insert_resource(authored);
        }

        load_skybox_cubemap(&mut world);

        let state = world.resource::<SkyboxLoadState>();
        assert_eq!(state.applied_for, None);
        assert!(state.pending.is_none());
    }
}

#[test]
fn a_sky_whose_faces_have_not_loaded_draws_nothing() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    world.insert_resource(AuthoredSkyCubemap(Some(sky(1.0))));

    load_skybox_cubemap(&mut world);
    load_skybox_cubemap(&mut world);

    assert!(!skybox_enabled(&world));
    let state = world.resource::<SkyboxLoadState>();
    let requested = state.pending.as_ref().map(|(pending, _)| *pending);
    assert!(
        requested == Some(sky(1.0)) || state.applied_for == Some(sky(1.0)),
        "the loader works on the authored sky"
    );
}

fn loaded_faces(sky: SkyCubemapSource, width: u32, height: u32) -> [Handle<Texture>; 6] {
    sky.faces.map(|id| {
        let handle = Handle::new(id);
        assert!(handle.set_loading());
        assert!(handle.set_loaded(rgba_face(width, height)));
        handle
    })
}

fn stale_owned_sky(world: &mut World, sky: SkyCubemapSource) {
    world.insert_resource(SkyboxLoadState {
        applied_for: Some(sky),
        ..Default::default()
    });
    world.insert_resource(Skybox {
        enabled: true,
        ..Default::default()
    });
    world.insert_resource(IblBuildState {
        built_for: Some(TextureHandle::PLACEHOLDER),
        build_count: 3,
        built_rotation: 0.0,
    });
}

#[test]
fn removing_a_scene_sky_disables_its_old_draw_and_ibl_source() {
    for authored in [Some(AuthoredSkyCubemap(None)), None] {
        let mut world = World::new();
        stale_owned_sky(&mut world, sky(1.0));
        if let Some(authored) = authored {
            world.insert_resource(authored);
        }

        load_skybox_cubemap(&mut world);

        assert!(!skybox_enabled(&world));
        let ibl = world.resource::<IblBuildState>();
        assert_eq!(ibl.built_for, None);
        assert_eq!(ibl.build_count, 3);
    }
}

#[test]
fn selecting_a_sky_without_loaded_faces_clears_the_previous_sky_and_ibl() {
    let mut world = World::new();
    stale_owned_sky(&mut world, sky(1.0));
    world.insert_resource(AuthoredSkyCubemap(Some(sky(2.0))));

    load_skybox_cubemap(&mut world);

    assert!(!skybox_enabled(&world));
    assert_eq!(world.resource::<IblBuildState>().built_for, None);
}

#[test]
fn a_failed_face_does_not_keep_the_previous_sky_draw_or_ibl() {
    let selected = sky(1.0);
    let handles = selected.faces.map(Handle::<Texture>::new);
    assert!(handles[0].set_loading());
    assert!(
        handles[0].set_failed(std::sync::Arc::new(acacia_loader::AssetError::NotFound(
            "missing sky face".to_string()
        ),))
    );
    let mut world = World::new();
    stale_owned_sky(&mut world, selected);
    world.resource_mut::<SkyboxLoadState>().pending = Some((selected, handles));

    world.insert_resource(AuthoredSkyCubemap(Some(selected)));
    load_skybox_cubemap(&mut world);

    assert!(!skybox_enabled(&world));
    assert_eq!(world.resource::<IblBuildState>().built_for, None);
}

#[test]
fn a_rejected_face_can_recover_under_the_same_asset_id() {
    let selected = sky(1.0);
    let handles = loaded_faces(selected, 4, 4);
    assert!(handles[0].reload_with(rgba_face(4, 8)));
    let repaired = handles[0].clone();
    let mut world = World::new();
    world.insert_resource(AuthoredSkyCubemap(Some(selected)));
    world.insert_resource(SkyboxLoadState {
        pending: Some((selected, handles)),
        ..Default::default()
    });

    load_skybox_cubemap(&mut world);
    assert_eq!(
        world.resource::<SkyboxLoadState>().applied_for,
        Some(selected)
    );

    assert!(repaired.reload_with(rgba_face(4, 4)));
    load_skybox_cubemap(&mut world);

    // The repaired images pass validation and wait for GPU prerequisites.
    assert_eq!(world.resource::<SkyboxLoadState>().applied_for, None);
}

#[test]
fn unchanged_rejected_payloads_are_reused_but_equal_bytes_in_a_new_arc_are_rechecked() {
    let selected = sky(1.0);
    let handles = loaded_faces(selected, 4, 8);
    let reloaded = handles[0].clone();
    let original = reloaded.get().unwrap();
    let mut world = World::new();
    world.insert_resource(AuthoredSkyCubemap(Some(selected)));
    world.insert_resource(SkyboxLoadState {
        pending: Some((selected, handles)),
        ..Default::default()
    });

    load_skybox_cubemap(&mut world);
    world.insert_resource(IblBuildState {
        built_for: Some(TextureHandle::PLACEHOLDER),
        build_count: 3,
        built_rotation: 0.0,
    });
    load_skybox_cubemap(&mut world);
    assert_eq!(
        world.resource::<IblBuildState>().built_for,
        Some(TextureHandle::PLACEHOLDER),
        "unchanged rejected images must not repeat invalidation",
    );

    assert!(reloaded.reload_with(rgba_face(4, 8)));
    let replacement = reloaded.get().unwrap();
    assert_eq!(replacement.data, original.data);
    assert!(!std::sync::Arc::ptr_eq(&original, &replacement));
    load_skybox_cubemap(&mut world);

    assert_eq!(
        world.resource::<IblBuildState>().built_for,
        None,
        "a new payload Arc must invalidate the processed images even when bytes match",
    );
}

mod gpu;
