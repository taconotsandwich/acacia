use super::*;

fn sprite(sort_key: u128, atlas: AssetId) -> CollectedSprite {
    CollectedSprite {
        sort_key,
        instance: crate::instance::SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: atlas,
        atlas_texture: None,
        atlas_alpha_mode: crate::sprite_asset::AlphaMode::Premultiplied,
        normal_map: None,
        normal_texture: None,
    }
}

#[test]
fn sprite_batches_stop_at_sort_boundaries_for_contributor_interleaving() {
    let atlas = AssetId::new();
    let sprites = [sprite(10, atlas), sprite(20, atlas)];
    let mut draws = Vec::new();
    collect_sprite_batches(&sprites, false, &mut draws);

    assert_eq!(draws.len(), 2);
    assert_eq!(draws[0].sort_key, 10);
    assert_eq!(draws[1].sort_key, 20);
}

#[test]
fn a_3d_view_depth_tests_its_sprites_only_against_a_single_sampled_depth() {
    use acacia_gpu::api::TextureFormat;
    use acacia_render::{
        CameraSourceKind, CurrentRenderCamera, CurrentRenderView, RenderViewSpace,
    };
    use glam::{Mat4, Quat};

    let mut world = World::new();
    world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        view_projection: Mat4::IDENTITY,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    });
    // Reading a multisampled depth would make the target multisampled under
    // the passes that draw into it single-sampled.
    for (sample_count, depth_tested) in [(1, true), (4, false)] {
        let mut graph = RenderGraph::new(64, 64);
        graph.set_sample_count(sample_count);
        graph.add_pass("opaque", |builder| {
            builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });
        RenderFeature2D::with_target("ldr").build(&mut graph, &world);

        let reads_depth = acacia_render::debug::to_dot(&graph).contains("[label=\"depth\"]");
        assert_eq!(reads_depth, depth_tested, "{sample_count}x");
    }
}
