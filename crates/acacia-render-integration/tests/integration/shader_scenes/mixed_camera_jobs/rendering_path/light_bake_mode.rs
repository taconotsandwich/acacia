//! GPU pixel and shadow-slot tests for [`LightBakeMode`]: `Baked` lights
//! upload no `GpuLight3D`, reserve no shadow slots, and draw zero direct light
//! across all five 3D light kinds, while `Realtime` and `Mixed` draw and cast
//! shadows identically even alongside `Baked` lights.

use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector2};
use std::f32::consts::FRAC_PI_4;

use acacia_app::App;
use acacia_gpu::GpuDevice;
use acacia_light3d::{
    DirectionalLight3D, DiscLight, LightBakeMode, LightShadowSlots, PointLight3D, RectLight, ShadowConfig,
    ShadowFilter, ShadowState, SpotLight3D,
};
use acacia_material::LightBuffer3D;
use glam::{Quat, Vec3};

use super::super::{Extra, NO_EXTRA, SIZE, pixel, render, world_space_app};
use super::{FACE, FORWARD, face_view, shadow_occluder, white};

#[derive(Clone, Copy, Debug)]
enum LightKind {
    Directional,
    Point,
    Spot,
    Rect,
    Disc,
}

const ALL_KINDS: [LightKind; 5] = [
    LightKind::Directional,
    LightKind::Point,
    LightKind::Spot,
    LightKind::Rect,
    LightKind::Disc,
];

fn spawn_kind(app: &mut App, kind: LightKind, mode: LightBakeMode) -> Entity {
    let entity = app.world.spawn();
    let (position, rotation) = match kind {
        LightKind::Directional => {
            app.world.add_component(
                entity,
                DirectionalLight3D::default()
                    .with_intensity(4.0)
                    .unwrap()
                    .with_casts_shadows(true)
                    .with_contact_shadows(true)
                    .with_bake_mode(mode),
            );
            (Vec3::ZERO, Quat::from_rotation_y(3.0 * FRAC_PI_4))
        }
        LightKind::Point => {
            app.world.add_component(
                entity,
                PointLight3D::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_range(30.0)
                    .unwrap()
                    .with_casts_shadows(true)
                    .with_contact_shadows(true)
                    .with_bake_mode(mode),
            );
            (FACE + Vec3::new(-8.0, 0.0, 8.0), Quat::IDENTITY)
        }
        LightKind::Spot => {
            app.world.add_component(
                entity,
                SpotLight3D::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_range(30.0)
                    .unwrap()
                    .with_outer_angle(0.75)
                    .unwrap()
                    .with_inner_angle(0.4)
                    .unwrap()
                    .with_casts_shadows(true)
                    .with_contact_shadows(true)
                    .with_bake_mode(mode),
            );
            (FACE + Vec3::new(-8.0, 0.0, 8.0), Quat::from_rotation_y(3.0 * FRAC_PI_4))
        }
        LightKind::Rect => {
            app.world.add_component(
                entity,
                RectLight::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_size(Vector2::new(0.5, 0.5))
                    .unwrap()
                    .with_casts_shadows(true)
                    .with_contact_shadows(true)
                    .with_bake_mode(mode),
            );
            (FACE + Vec3::new(-8.0, 0.0, 8.0), Quat::from_rotation_y(3.0 * FRAC_PI_4))
        }
        LightKind::Disc => {
            app.world.add_component(
                entity,
                DiscLight::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_radius(0.35)
                    .unwrap()
                    .with_casts_shadows(true)
                    .with_contact_shadows(true)
                    .with_bake_mode(mode),
            );
            (FACE + Vec3::new(-8.0, 0.0, 8.0), Quat::from_rotation_y(3.0 * FRAC_PI_4))
        }
    };
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .to_world(),
    );
    entity
}

struct ShadowSummary {
    light_slots: Vec<LightShadowSlots>,
    cascades: usize,
    local_shadows: usize,
}

fn draw_scene(
    gpu: &GpuDevice,
    extra: Extra,
    blocker: bool,
    setup: impl FnOnce(&mut App),
) -> ([u8; 4], u32, ShadowSummary) {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), extra);
    face_view(&mut app, camera, 12.0);
    {
        let mut config = app.world.resource_mut::<ShadowConfig>();
        config.filter = ShadowFilter::Hard;
        config.depth_bias = 0.0001;
    }
    setup(&mut app);
    if blocker {
        shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
    }
    let rgba = pixel(&render(&mut app, &target, gpu), SIZE / 2);
    assert_eq!(rgba[3], 255, "lit receiver must draw");
    let light_count = app.world.resource::<LightBuffer3D>().count;
    let shadows = app.world.resource::<ShadowState>();
    let summary = ShadowSummary {
        light_slots: shadows.light_slots.clone(),
        cascades: shadows.cascades.len(),
        local_shadows: shadows.local_shadows.len(),
    };
    (rgba, light_count, summary)
}

#[test]
fn baked_lights_contribute_no_direct_light_or_shadow_slots_across_all_five_kinds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (path_name, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
        let (unlit, zero_count, zero_shadows) = draw_scene(&gpu, extra, false, |_| {});
        assert_eq!(zero_count, 0);
        assert!(zero_shadows.light_slots.is_empty());

        for kind in ALL_KINDS {
            let (baked_rgba, baked_count, baked_shadows) = draw_scene(&gpu, extra, false, |app| {
                spawn_kind(app, kind, LightBakeMode::Baked);
            });
            assert_eq!(
                baked_count, 0,
                "{path_name}/{kind:?}: Baked light must upload no GpuLight3D"
            );
            assert!(
                baked_shadows.light_slots.is_empty() && baked_shadows.cascades == 0 && baked_shadows.local_shadows == 0,
                "{path_name}/{kind:?}: Baked light must reserve no shadow slots: {:?}",
                baked_shadows.light_slots
            );
            assert_eq!(
                baked_rgba, unlit,
                "{path_name}/{kind:?}: Baked light must contribute zero direct light"
            );

            let (realtime_lit, realtime_count, realtime_shadows) = draw_scene(&gpu, extra, false, |app| {
                spawn_kind(app, kind, LightBakeMode::Realtime);
            });
            let (mixed_lit, mixed_count, mixed_shadows) = draw_scene(&gpu, extra, false, |app| {
                spawn_kind(app, kind, LightBakeMode::Mixed);
            });
            let (realtime_shadowed, _, _) = draw_scene(&gpu, extra, true, |app| {
                spawn_kind(app, kind, LightBakeMode::Realtime);
            });
            let (mixed_shadowed, _, _) = draw_scene(&gpu, extra, true, |app| {
                spawn_kind(app, kind, LightBakeMode::Mixed);
            });

            assert_eq!(realtime_count, 1, "{path_name}/{kind:?}: Realtime light uploads");
            assert_eq!(mixed_count, 1, "{path_name}/{kind:?}: Mixed light uploads");
            assert_eq!(realtime_shadows.light_slots.len(), 1);
            assert_eq!(mixed_shadows.light_slots.len(), 1);
            assert_eq!(realtime_shadows.light_slots[0].light_index, 0);
            assert_eq!(mixed_shadows.light_slots[0].light_index, 0);
            assert!(
                realtime_lit[0] > unlit[0].saturating_add(40),
                "{path_name}/{kind:?}: Realtime light must brighten receiver ({realtime_lit:?} vs {unlit:?})"
            );
            assert!(
                realtime_shadowed[0] + 30 < realtime_lit[0],
                "{path_name}/{kind:?}: Realtime light must cast shadows ({realtime_shadowed:?} vs {realtime_lit:?})"
            );
            assert_eq!(
                mixed_lit, realtime_lit,
                "{path_name}/{kind:?}: Mixed must light identically to Realtime"
            );
            assert_eq!(
                mixed_shadowed, realtime_shadowed,
                "{path_name}/{kind:?}: Mixed must shadow identically to Realtime"
            );
        }
    }
}

#[test]
fn baked_lights_never_steal_shadow_slots_or_shift_indices_of_realtime_and_mixed_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut baked_entities = Vec::new();
    let mut live_entities = Vec::new();
    let (lit, count, shadows) = draw_scene(&gpu, NO_EXTRA, false, |app| {
        for kind in ALL_KINDS {
            baked_entities.push(spawn_kind(app, kind, LightBakeMode::Baked));
        }
        live_entities.push(spawn_kind(app, LightKind::Directional, LightBakeMode::Realtime));
        live_entities.push(spawn_kind(app, LightKind::Point, LightBakeMode::Mixed));
        live_entities.push(spawn_kind(app, LightKind::Spot, LightBakeMode::Realtime));
        live_entities.push(spawn_kind(app, LightKind::Rect, LightBakeMode::Mixed));
        live_entities.push(spawn_kind(app, LightKind::Disc, LightBakeMode::Realtime));
    });
    assert_eq!(count, 5, "only the 5 Realtime/Mixed lights enter LightBuffer3D");
    let slot_pairs: Vec<(Entity, u32)> = shadows
        .light_slots
        .iter()
        .map(|slot| (slot.light, slot.light_index))
        .collect();
    let expected: Vec<(Entity, u32)> = live_entities
        .iter()
        .copied()
        .enumerate()
        .map(|(index, entity)| (entity, index as u32))
        .collect();
    assert_eq!(
        slot_pairs, expected,
        "shadow slot indices must align 0..5 with Realtime/Mixed lights and exclude all Baked lights"
    );
    for baked in &baked_entities {
        assert!(
            !shadows.light_slots.iter().any(|slot| slot.light == *baked),
            "Baked light {baked:?} must hold no shadow slot"
        );
    }

    let (shadowed, _, _) = draw_scene(&gpu, NO_EXTRA, true, |app| {
        for kind in ALL_KINDS {
            spawn_kind(app, kind, LightBakeMode::Baked);
        }
        spawn_kind(app, LightKind::Directional, LightBakeMode::Realtime);
    });
    let (realtime_only_lit, _, _) = draw_scene(&gpu, NO_EXTRA, false, |app| {
        spawn_kind(app, LightKind::Directional, LightBakeMode::Realtime);
    });
    let (realtime_only_shadowed, _, _) = draw_scene(&gpu, NO_EXTRA, true, |app| {
        spawn_kind(app, LightKind::Directional, LightBakeMode::Realtime);
    });
    assert!(lit[0] > 40);
    assert!(realtime_only_shadowed[0] + 30 < realtime_only_lit[0]);
    assert_eq!(
        shadowed, realtime_only_shadowed,
        "Baked directional light before Realtime directional light must not break CSM shadowing"
    );
}
