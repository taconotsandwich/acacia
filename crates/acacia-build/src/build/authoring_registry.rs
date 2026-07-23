//! The build tool's authoring-side component registry.
//!
//! Players decode only descriptor-id component keys, so the node packer must
//! rewrite authored component names before any node data ships. That rewrite
//! needs every engine package's descriptor schema without booting a runtime
//! app, so this module assembles them directly from each package crate's
//! registration functions. A component missing here cannot be hand-authored
//! in TOML worlds; packing fails loudly rather than shipping a key no player
//! can decode.

use acacia_node::NodeComponentRegistry;

pub(super) fn authoring_component_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();

    acacia_node::register_layers_node_descriptor(&mut registry);

    acacia_render::camera_serde::register_camera_descriptor(&mut registry);
    acacia_render::mesh_renderer_serde::register_mesh_renderer_descriptor(&mut registry);
    acacia_render::mesh_filter_serde::register_mesh_filter_descriptor(&mut registry);
    acacia_render::node_descriptors::register_skinned_mesh_renderer_descriptor(&mut registry);
    acacia_render::node_descriptors::register_billboard_renderer_descriptor(&mut registry);
    acacia_render::node_descriptors::register_decal_descriptor(&mut registry);
    acacia_render::node_descriptors::register_directional_light_descriptor(&mut registry);
    acacia_render::node_descriptors::register_point_light_descriptor(&mut registry);
    acacia_render::node_descriptors::register_spot_light_descriptor(&mut registry);

    acacia_render2d::camera2d_serde::register_camera2d_descriptor(&mut registry);
    acacia_render2d::sprite_renderer_serde::register_sprite_renderer_descriptor(&mut registry);
    acacia_render2d::animator2d_serde::register_animator2d_descriptor(&mut registry);
    acacia_render2d::sort_serde::register_ysort_descriptor(&mut registry);
    acacia_render2d::sort_serde::register_isometric_sort_descriptor(&mut registry);
    acacia_render2d::sort_serde::register_parallax_layer_descriptor(&mut registry);

    acacia_tilemap::register_tilemap_descriptor(&mut registry);
    acacia_tilemap::register_tilemap_animator_descriptor(&mut registry);

    acacia_ui::register_ui_canvas_descriptor(&mut registry);
    acacia_graph_view_ui::register_graph_view_descriptor(&mut registry);

    acacia_audio::register_audio_source3d_descriptor(&mut registry);
    acacia_audio::register_audio_source2d_descriptor(&mut registry);
    acacia_audio::register_audio_listener3d_descriptor(&mut registry);
    acacia_audio::register_audio_listener2d_descriptor(&mut registry);

    acacia_animation::node_descriptors::register_animation_node_descriptors(&mut registry);

    acacia_navigation::register_nav_mesh_surface_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_surface_2d_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_agent_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_agent_2d_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_obstacle_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_obstacle_2d_descriptor(&mut registry);
    acacia_navigation::register_nav_mesh_area_modifier_descriptor(&mut registry);
    acacia_navigation::register_off_mesh_link_descriptor(&mut registry);

    acacia_terrain::register_terrain_descriptor(&mut registry);

    acacia_physics3d::register_collider_descriptor(&mut registry);
    acacia_physics3d::register_collider_props_descriptor(&mut registry);
    acacia_physics3d::register_rigidbody_descriptor(&mut registry);
    acacia_physics3d::register_character_controller_descriptor(&mut registry);

    acacia_physics2d::register_rigidbody_descriptor_2d(&mut registry);
    acacia_physics2d::register_layers2d_descriptor_2d(&mut registry);
    acacia_physics2d::register_collider_props_descriptor_2d(&mut registry);
    acacia_physics2d::register_character_controller_descriptor_2d(&mut registry);
    acacia_physics2d::register_collider_descriptor_2d(&mut registry);

    acacia_cloth::register_cloth_descriptor(&mut registry);

    acacia_light2d::register_ambientlight2d_descriptor(&mut registry);
    acacia_light2d::register_directionallight2d_descriptor(&mut registry);
    acacia_light2d::register_pointlight2d_descriptor(&mut registry);
    acacia_light2d::register_shadowcaster2d_descriptor(&mut registry);

    acacia_vfx::register_emitter_descriptors(&mut registry);

    acacia_video::register_video_descriptors(&mut registry);

    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the assembly against silent re-export or feature-gate drift:
    /// every hand-authorable component name a 2D or 3D world can use must
    /// resolve to a descriptor with a stable id.
    #[test]
    fn authoring_registry_resolves_authorable_component_names() {
        let registry = authoring_component_registry();
        for name in [
            "Layers",
            "Camera3D",
            "MeshRenderer3D",
            "Camera2D",
            "SpriteRenderer2D",
            "Animator2D",
            "Tilemap",
            "TilemapAnimator",
            "UICanvas",
            "AudioSource2D",
            "AudioSource3D",
            "NavMeshAgent",
            "Terrain",
            "Rigidbody3D",
            "Rigidbody2D",
            "Cloth3D",
            "PointLight2D",
            "ParticleEmitter",
            "ParticleEmitter2D",
            "VideoPlayer",
        ] {
            let descriptor = registry
                .get_by_name(name)
                .unwrap_or_else(|| panic!("'{name}' must be registered for authoring"));
            assert_eq!(
                descriptor.descriptor.id,
                descriptor.component_descriptor.key.descriptor_id(),
                "'{name}' descriptor id must derive from its key"
            );
        }
    }
}
