use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

#[test]
fn overlay_camera_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(10, 1);
    let cam = PendingCamera3D {
        lens_field_of_view: 1.25,
        priority: 7,
        ..Default::default()
    };
    overlay_record_camera(entity, cam);

    assert_eq!(overlay_get_camera(entity), Some(cam));
    end_script_overlay();
}

#[test]
fn overlay_begin_end_clears_camera() {
    let entity = Entity::new(12, 1);
    begin_script_overlay();
    overlay_record_camera(entity, PendingCamera3D::default());
    assert!(overlay_get_camera(entity).is_some());
    end_script_overlay();
    assert!(
        overlay_get_camera(entity).is_none(),
        "end_script_overlay must clear pending camera writes"
    );

    begin_script_overlay();
    overlay_record_camera(entity, PendingCamera3D::default());
    begin_script_overlay();
    assert!(
        overlay_get_camera(entity).is_none(),
        "begin_script_overlay must clear any prior pending camera writes"
    );
    end_script_overlay();
}

#[test]
fn overlay_camera_isolates_entities() {
    begin_script_overlay();
    let a = Entity::new(13, 1);
    let b = Entity::new(14, 1);
    overlay_record_camera(a, PendingCamera3D::default());
    assert!(overlay_get_camera(a).is_some());
    assert!(
        overlay_get_camera(b).is_none(),
        "writing camera for A must not create a pending entry for B"
    );
    end_script_overlay();
}

#[test]
fn mesh_component_and_color_writes_merge_in_both_orders() {
    let entity = Entity::new(43, 1);
    begin_script_overlay();
    overlay_record_mesh_renderer_color(entity, [0.5; 4]);
    overlay_record_mesh_renderer(entity, [1; 16], 2, 3, 1, 0, 4.0);
    let pending = overlay_get_mesh_renderer(entity).unwrap();
    assert_eq!(pending.color, Some([0.5; 4]));
    assert_eq!(pending.material, Some([1; 16]));
    assert_eq!(pending.sort_order, Some(2));
    assert_eq!(pending.sort_layer, Some(3));
    assert_eq!(pending.casts_shadows, Some(1));
    assert_eq!(pending.global_illumination, Some(0));
    assert_eq!(pending.lightmap_scale, Some(4.0));
    overlay_record_mesh_renderer_color(entity, [0.25; 4]);
    let pending = overlay_get_mesh_renderer(entity).unwrap();
    assert_eq!(pending.color, Some([0.25; 4]));
    assert_eq!(pending.material, Some([1; 16]));
    begin_script_overlay();
    assert!(overlay_get_mesh_renderer(entity).is_none());
    end_script_overlay();
}

#[test]
fn overlay_decal_record_get_round_trips() {
    let entity = Entity::new(44, 1);
    let decal = PendingDecal {
        material: [7; 16],
        priority: 3,
        layer_mask: 0b101,
        channels: 1,
    };
    begin_script_overlay();
    assert!(overlay_get_decal(entity).is_none());
    overlay_record_decal(entity, decal);
    assert_eq!(overlay_get_decal(entity), Some(decal));
    end_script_overlay();
    assert!(overlay_get_decal(entity).is_none());
}

#[test]
fn overlay_mesh_filter_record_get_round_trips() {
    let entity = Entity::new(45, 1);
    let mesh = crate::ffi_types::FfiMeshRef {
        kind: 1,
        _pad: [0; 7],
        handle: 0,
        asset_id: [9; 16],
    };
    begin_script_overlay();
    assert!(overlay_get_mesh_filter(entity).is_none());
    overlay_record_mesh_filter(entity, mesh);
    assert_eq!(overlay_get_mesh_filter(entity), Some(mesh));
    end_script_overlay();
    assert!(overlay_get_mesh_filter(entity).is_none());
}
