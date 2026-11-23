//! The scenes the render pass benchmarks time draw what their cases say they
//! time. What the passes cost is the benchmarks' business.

use std::collections::BTreeMap;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Active, ChangeReader, Entity};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::ShadowState;
use acacia_line::LineGpuResources;
use acacia_material::DiffusionProfileTable;
use acacia_material::light_buffer::LightBuffer3D;
use acacia_render::{FrameTarget, GpuProfiler};
use acacia_render3d::MaterialOverrides;
#[cfg(all(
    feature = "acacia-rendering3d",
    any(feature = "acacia-animation3d", feature = "acacia-cloth")
))]
use acacia_render3d::MeshVertexOverrideStore;
use acacia_tilemap::TilemapGpuPreparedFrame;

mod coverage;
#[path = "../../../benches/render_pass_scenes.rs"]
mod scenes;

use scenes::{HEIGHT, SCATTER_DISTANCE, WIDTH, frame_passes, pass_time};

const COVERED: usize = (WIDTH * HEIGHT * 3 / 10) as usize;
/// Frames per state: the first frame after a toggle and some that follow it.
const FRAMES: usize = 4;

#[test]
fn the_directional_pcss_scene_draws_its_cascades_only_while_they_are_on() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, light) = scenes::shadow_scene(&gpu, false);
    scenes::start_timing(&mut app, &gpu);
    for enabled in [false, true, false] {
        scenes::set_cascades(&mut app, light, enabled);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(
                pass_time(&passes, |name| name.contains("deferred_lighting")) > 0.0,
                "the deferred lighting pass must be timed"
            );
            if enabled {
                assert_eq!(app.world.resource::<ShadowState>().cascades.len(), 4);
                assert!(
                    pass_time(&passes, |name| name.starts_with("shadow_")) > 0.0,
                    "the cascade passes must be timed"
                );
            }
        }
    }
}

#[test]
fn the_line_scene_draws_every_line_in_its_ribbon_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = scenes::effects::line_scene(&gpu, 50);
    scenes::start_timing(&mut app, &gpu);
    for _ in 0..FRAMES {
        let passes = frame_passes(&mut app, &gpu);
        assert!(
            pass_time(&passes, |name| name == "line_ribbons") > 0.0,
            "the line ribbon pass must be timed"
        );
        assert_eq!(app.world.resource::<LineGpuResources>().draw_count(), 50);
    }
}

#[test]
fn the_contact_shadow_scene_runs_its_compute_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, _) = scenes::shadow_scene(&gpu, true);
    scenes::start_timing(&mut app, &gpu);
    for _ in 0..FRAMES {
        let passes = frame_passes(&mut app, &gpu);
        assert!(
            pass_time(&passes, |name| name == "contact_shadows") > 0.0,
            "the contact compute pass must be timed"
        );
    }
}

/// [`FRAMES`] checked frames of a rect light scene, then its pixels.
fn rect_light_frames(
    app: &mut App,
    gpu: &GpuDevice,
    lights: [Entity; 8],
    enabled: bool,
    lighting_pass: &str,
) -> Vec<u8> {
    scenes::set_rect_lights(app, lights, enabled);
    for _ in 0..FRAMES {
        let passes = frame_passes(app, gpu);
        assert!(
            pass_time(&passes, |name| name == lighting_pass) > 0.0
                && pass_time(&passes, |name| name == "light_clusters") > 0.0,
            "lighting and clusters require timestamps"
        );
        assert_eq!(app.world.resource::<LightBuffer3D>().count, if enabled { 8 } else { 0 });
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
    }
    let target = app.world.resource::<FrameTarget>();
    target.render_result().expect("the timed output must actually render");
    assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).unwrap(),
        target.width,
        target.height,
    ))
}

#[test]
fn eight_rect_lights_light_every_pixel_on_the_deferred_and_forward_paths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (forward, pass) in [(false, "deferred_lighting"), (true, "forward_opaque_pbr")] {
        let (mut app, lights) = scenes::rect_light_scene(&gpu, forward);
        scenes::start_timing(&mut app, &gpu);
        let baseline = rect_light_frames(&mut app, &gpu, lights, false, pass);
        let illuminated = rect_light_frames(&mut app, &gpu, lights, true, pass);
        // The light buffer empties again when the lights go off.
        rect_light_frames(&mut app, &gpu, lights, false, pass);
        assert_eq!(baseline.len(), (WIDTH * HEIGHT * 4) as usize);
        assert_eq!(illuminated.len(), baseline.len());
        for (plain, lit) in baseline.as_chunks::<4>().0.iter().zip(illuminated.as_chunks::<4>().0) {
            assert_eq!(lit[3], 255);
            assert!(
                u16::from(lit[1]) >= u16::from(plain[1]) + 16,
                "eight actual lights must illuminate every receiver pixel: {plain:?} to {lit:?}"
            );
        }
    }
}

#[cfg(all(
    feature = "acacia-rendering3d",
    any(feature = "acacia-animation3d", feature = "acacia-cloth")
))]
#[test]
fn the_deformation_scenes_deform_every_mesh_in_every_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut cases = Vec::new();
    #[cfg(feature = "acacia-animation3d")]
    cases.push((scenes::deform::static_morph_scene(&gpu, 8, 2), "skinned_mesh_deform"));
    #[cfg(feature = "acacia-cloth")]
    cases.push((scenes::deform::cloth_scene(&gpu, 8, 2), "mesh_surface_frame"));
    for (mut app, pass) in cases {
        scenes::start_timing(&mut app, &gpu);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            // A pass is only recorded on a frame whose inputs changed.
            assert!(
                pass_time(&passes, |name| name == pass) > 0.0,
                "{pass} must run in every frame"
            );
        }
        assert_eq!(app.world.resource::<MeshVertexOverrideStore>().len(), 2);
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
    }
}

#[cfg(feature = "acacia-lighting2d")]
#[test]
fn the_2d_light_scenes_light_and_shadow_their_sprites() {
    use scenes::lights2d::{Lights, lit_scene};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (lights, ran) in [
        (Lights::None, &["sprites"][..]),
        (Lights::Points(16), &["sprites", "light2d"]),
        (Lights::Points(256), &["sprites", "light2d"]),
        (Lights::Shadowed(16), &["sprites", "light2d", "shadow2d"]),
    ] {
        let mut app = lit_scene(&gpu, lights);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            for pass in ran {
                assert!(
                    pass_time(&passes, |name| name == *pass) > 0.0,
                    "{lights:?}: {pass} must be timed"
                );
            }
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
    }
}

#[test]
fn the_opaque_scene_draws_each_cube_once_in_the_gbuffer_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = scenes::opaque_scene(&gpu, 2_000);
    scenes::start_timing(&mut app, &gpu);
    for _ in 0..FRAMES {
        let passes = frame_passes(&mut app, &gpu);
        assert!(
            pass_time(&passes, |name| name == "gbuffer") > 0.0,
            "the G-buffer pass must be timed"
        );
        assert_eq!(
            app.world.resource::<acacia_material::DrawLists>().gbuffer.len(),
            2_000,
            "every cube is in view"
        );
    }
    assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
}

#[test]
fn the_transparent_and_billboard_scenes_draw_every_entity_in_the_transparent_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (label, mut app) in [
        ("transparent", scenes::transparent_scene(&gpu, 256)),
        ("billboard", scenes::billboard_scene(&gpu, 256)),
    ] {
        scenes::start_timing(&mut app, &gpu);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(
                pass_time(&passes, |name| name == "transparent") > 0.0,
                "{label}: the transparent pass must be timed"
            );
            assert_eq!(
                app.world.resource::<acacia_material::DrawLists>().transparent.len(),
                256,
                "{label}: every entity is in view"
            );
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
    }
}

#[test]
fn overridden_objects_share_the_material_group_and_read_their_own_table_entry() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (pass, mut app) in [
        ("gbuffer", scenes::opaque_scene(&gpu, 200)),
        ("transparent", scenes::transparent_scene(&gpu, 200)),
        ("transparent", scenes::billboard_scene(&gpu, 200)),
    ] {
        scenes::overrides::override_base_color(&mut app, 10);
        let mut objects = Vec::new();
        app.world
            .query_each::<(Entity, &MaterialOverrides), Active, ()>(|(object, _)| objects.push(object));
        scenes::start_timing(&mut app, &gpu);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(pass_time(&passes, |name| name == pass) > 0.0, "{pass} must be timed");
            let lists = app.world.resource::<acacia_material::DrawLists>();
            let groups: Vec<_> = lists
                .gbuffer
                .iter()
                .map(|draw| draw.material_bind_groups.gbuffer)
                .chain(
                    lists
                        .transparent
                        .iter()
                        .map(|draw| draw.material_bind_groups.transparent),
                )
                .collect();
            assert_eq!(groups.len(), 200, "{pass}: every object is in view");
            let distinct: std::collections::HashSet<_> = groups.into_iter().map(Option::unwrap).collect();
            assert_eq!(distinct.len(), 1, "{pass}: every object binds the shared material");
            let table = app.world.resource::<acacia_render3d::InstanceTable>();
            let own: Vec<u32> = objects
                .iter()
                .map(|&object| table.override_slot_of(object))
                .filter(|&slot| slot != 0)
                .collect();
            assert_eq!(own.len(), 20, "{pass}: one object in ten has values of its own");
            let entries: std::collections::HashSet<_> = own.into_iter().collect();
            assert_eq!(entries.len(), 20, "{pass}: no two objects share a table entry");
        }
    }
}

#[test]
fn the_subsurface_scene_covers_thirty_percent_and_gathers_only_while_it_is_on() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = scenes::subsurface_scene(&gpu);
    coverage::assert_thirty_percent(&mut app, &gpu);
    let expected = [SCATTER_DISTANCE, SCATTER_DISTANCE * 0.4, SCATTER_DISTANCE * 0.15];
    assert!(
        app.world
            .resource::<DiffusionProfileTable>()
            .gpu_profiles()
            .iter()
            .any(|profile| profile.scatter[..3] == expected)
    );
    scenes::start_timing(&mut app, &gpu);
    for enabled in [false, true, false] {
        scenes::set_subsurface(&mut app, enabled);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(
                !passes.iter().any(|(name, _)| name == "subsurface_timing_coverage"),
                "coverage instrumentation must be absent from timed frames"
            );
            let lighting: Vec<_> = passes
                .iter()
                .filter(|(name, _)| name.contains("deferred_lighting"))
                .collect();
            let scattering: Vec<_> = passes.iter().filter(|(name, _)| name == "subsurface").collect();
            assert_eq!(lighting.len(), 1, "one full-resolution deferred output");
            assert_eq!(scattering.len(), usize::from(enabled));
            for (_, us) in lighting.iter().chain(&scattering) {
                assert!(us.is_finite() && *us > 0.0);
            }
        }
    }
    assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
}

#[test]
fn the_tilemap_scenes_cover_the_view_with_every_layer_in_the_painter_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for iso in [false, true] {
        let mut app = scenes::effects::tilemap_scene(&gpu, 256, 2, iso);
        scenes::start_timing(&mut app, &gpu);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(
                pass_time(&passes, |name| name == "sprites") > 0.0,
                "the painter pass must be timed"
            );
            assert_eq!(
                app.world.resource::<TilemapGpuPreparedFrame>().draws().len(),
                2,
                "one draw a layer"
            );
        }
        let target = app.world.resource::<FrameTarget>();
        assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            target.width,
            target.height,
        ));
        // Every atlas texel has a blue half; the clear colour is black.
        let uncovered = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3] == [0, 0, 0])
            .count();
        assert_eq!(uncovered, 0, "iso {iso}: tiles must cover the whole view");
    }
}

/// Each particle scene is larger than the one before, and the largest fits
/// the default particle budget, so no scene's spawns are throttled.
#[test]
fn the_particle_scenes_grow_within_the_default_budget() {
    let total = |scale: scenes::effects::ParticleScale| scale.emitters * scale.particles;
    let scales = [
        scenes::effects::PARTICLES_INDIE,
        scenes::effects::PARTICLES_AA,
        scenes::effects::PARTICLES_AAA,
    ];
    for pair in scales.windows(2) {
        assert!(total(pair[0]) < total(pair[1]));
    }
    assert!(total(scenes::effects::PARTICLES_AAA) <= acacia_vfx::DEFAULT_GLOBAL_PARTICLE_BUDGET);
}

/// The scene builder checks that its emitters are full; here they draw in the
/// timed particle pass, billboards and trails alike, white over the red clear.
#[test]
fn the_particle_scenes_draw_their_particles_in_the_particle_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for trail in [false, true] {
        let mut app = scenes::effects::particle_scene(&gpu, scenes::effects::PARTICLES_INDIE, trail);
        scenes::start_timing(&mut app, &gpu);
        for _ in 0..FRAMES {
            let passes = frame_passes(&mut app, &gpu);
            assert!(
                pass_time(&passes, |name| name == "vfx_billboard") > 0.0,
                "the particle pass must be timed (trail {trail})"
            );
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
        let target = app.world.resource::<FrameTarget>();
        target.render_result().expect("the timed output must actually render");
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            target.width,
            target.height,
        ));
        let drawn = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[1] >= 32).count();
        assert!(
            drawn >= (WIDTH * HEIGHT / 1000) as usize,
            "the particles must cover the frame in places (trail {trail}), {drawn} pixels"
        );
    }
}

#[test]
fn the_particle_scene_draws_even_when_pipelines_compile_asynchronously() {
    if acacia_gpu::test_helpers::try_init_gpu().is_none() {
        return;
    }
    let config = acacia_gpu::test_helpers::gpu_test_graphics_config();
    let gpu = GpuDevice::new_with_config(&config).expect("fresh test GPU initializes");
    {
        let mut app = scenes::effects::particle_scene_unwarmed(&gpu, scenes::effects::PARTICLES_INDIE, false);
        let mut drawn = 0usize;
        for _ in 0..120 {
            app.run_frame(acacia_app::FrameExecution::UpdateAndRender);
            gpu.poll_wait().expect("frame submission completes");
            let target = app.world.resource::<FrameTarget>();
            target.render_result().expect("the timed output must actually render");
            let textures = app.world.resource::<TextureStore>();
            let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                &gpu,
                textures.texture(target.texture).unwrap(),
                target.width,
                target.height,
            ));
            drawn = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[1] >= 32).count();
            if drawn >= (WIDTH * HEIGHT / 1000) as usize {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            drawn >= (WIDTH * HEIGHT / 1000) as usize,
            "async pipeline compilation must eventually draw particles, drew {drawn} pixels"
        );
    }
    {
        let gpu_fresh = GpuDevice::new_with_config(&config).expect("fresh async GPU initializes");
        {
            let mut app = scenes::effects::particle_scene(&gpu_fresh, scenes::effects::PARTICLES_INDIE, false);
            app.run_frame(acacia_app::FrameExecution::UpdateAndRender);
            gpu_fresh.poll_wait().expect("warmed frame submission completes");
            let target = app.world.resource::<FrameTarget>();
            target.render_result().expect("the warmed output must actually render");
            let textures = app.world.resource::<TextureStore>();
            let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                &gpu_fresh,
                textures.texture(target.texture).unwrap(),
                target.width,
                target.height,
            ));
            let drawn = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[1] >= 32).count();
            assert!(
                drawn >= (WIDTH * HEIGHT / 1000) as usize,
                "warmed particle scene must draw on its very first measured frame, drew {drawn} pixels"
            );
        }
        gpu_fresh
            .poll_and_destroy()
            .expect("destroy fresh GPU after completion");
    }
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

#[test]
fn the_sprite_scenes_draw_visible_sprites_in_the_painter_pass() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = scenes::effects::sprite_scene(&gpu, 1_000, 4);
    scenes::start_timing(&mut app, &gpu);
    for _ in 0..FRAMES {
        let passes = frame_passes(&mut app, &gpu);
        assert!(
            pass_time(&passes, |name| name == "sprites") > 0.0,
            "the painter pass must be timed"
        );
    }
    let target = app.world.resource::<FrameTarget>();
    assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(target.texture).unwrap(),
        target.width,
        target.height,
    ));
    let drawn = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[..3] != [0, 0, 0])
        .count();
    assert!(drawn >= 64 * 64, "visible sprites must draw pixels onto the target");
}

/// Frames that load, build and upload what a scene shows, so that the next one
/// has nothing left to do.
const SETTLING_FRAMES: usize = 6;

/// The components one more frame of the settled scene marks changed, by name,
/// each with the number of its rows.
fn changed_by_an_idle_frame(app: &mut App, gpu: &GpuDevice) -> BTreeMap<&'static str, usize> {
    let frame = |app: &mut App| {
        app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().expect("the frame completes");
    };
    for _ in 0..SETTLING_FRAMES {
        frame(app);
    }
    let settled = ChangeReader::from_cursor(app.world.change_cursor());
    frame(app);
    let read = app.world.change_read(&settled);
    app.world
        .component_registry()
        .iter()
        .filter_map(|component| {
            let rows = app.world.iter_component_changes_by_id(component.type_id, read).count();
            (rows > 0).then_some((component.name, rows))
        })
        .collect()
}

#[test]
fn an_idle_frame_marks_no_component_changed() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut changed = Vec::new();
    let mut check = |scene: &'static str, mut app: App| {
        let components = changed_by_an_idle_frame(&mut app, &gpu);
        if !components.is_empty() {
            changed.push((scene, components));
        }
    };
    check("shadows", scenes::shadow_scene(&gpu, false).0);
    check("contact shadows", scenes::shadow_scene(&gpu, true).0);
    check("rect lights", scenes::rect_light_scene(&gpu, true).0);
    check("opaque", scenes::opaque_scene(&gpu, 9));
    check("transparent", scenes::transparent_scene(&gpu, 9));
    check("billboards", scenes::billboard_scene(&gpu, 9));
    check("tilemap", scenes::effects::tilemap_scene(&gpu, 8, 2, false));
    check("lines", scenes::effects::line_scene(&gpu, 3));
    check("sprites", scenes::effects::sprite_scene(&gpu, 64, 2));

    assert_eq!(changed, []);
}
