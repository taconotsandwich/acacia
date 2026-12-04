use acacia_render::camera::{CurrentRenderCameraOutput, EnvironmentEffects};
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{CameraClearMode, RenderGraph};
use acacia_rhi::TextureFormat;
use glam::Vec2;

use super::{SpriteRenderer, collect_sprites, loaded_atlas, loaded_sprite, make_global, world_with_camera};
use crate::frame_prep::SpritePreparedFrame;

#[test]
fn motion_pass_requires_requested_motion_depth_and_a_motion_target() {
    let mut world = world_with_camera((64, 64));
    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(loaded_sprite(loaded_atlas())));
    world.add_component(entity, make_global(Vec2::ZERO));
    let sprites = collect_sprites(&world).sprites;
    assert_eq!(sprites.len(), 1);
    world.insert_resource(SpritePreparedFrame {
        sprites,
        ..Default::default()
    });

    for requested in [false, true] {
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: CameraClearMode::SolidColor,
            clears_color: true,
            clears_depth: true,
            draws_sky: false,
            environment_effects: EnvironmentEffects::default(),
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: requested,
            jitters: false,
        });
        for has_target in [false, true] {
            for depth in [None, Some(TextureFormat::Depth32Float)] {
                let mut graph = RenderGraph::new(64, 64);
                graph.add_pass("opaque", |builder| {
                    builder.write_depth("depth", TextureFormat::Depth32Float);
                    if has_target {
                        builder.write_color(MOTION, MOTION_FORMAT);
                    }
                });

                crate::render_feature::motion::build(&mut graph, &world, depth);

                let expected = if requested && has_target && depth.is_some() {
                    vec!["opaque", "world_sprite_motion"]
                } else {
                    vec!["opaque"]
                };
                assert_eq!(
                    acacia_render::debug::pass_names(&graph),
                    expected,
                    "requested={requested}, target={has_target}, depth={depth:?}"
                );
            }
        }
    }
}
