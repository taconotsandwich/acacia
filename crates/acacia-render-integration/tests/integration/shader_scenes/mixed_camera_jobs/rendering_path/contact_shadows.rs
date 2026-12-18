use super::*;
use acacia_material::ContactShadowConfig;

#[derive(Clone, Copy, Debug)]
struct Scene {
    path: i64,
    samples: u32,
    scale: f32,
    half: bool,
    local: bool,
    secondary: bool,
    zone_length: Option<f32>,
}

fn contact_pixel(gpu: &GpuDevice, scene: Scene, enabled: bool, blocker: bool, transparent: bool) -> [u8; 4] {
    let material = if transparent {
        PbrMaterial {
            alpha_mode: AlphaMode::Blend,
            ..white()
        }
    } else {
        white()
    };
    let (mut app, target, camera, _) = world_space_app(gpu, scene.samples, material, NO_EXTRA);
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        contact_shadows: Some(ContactShadowConfig {
            length: 3.0,
            steps: 64,
            thickness: 0.4,
            half_resolution: scene.half,
            ..Default::default()
        }),
        ..Default::default()
    }));
    author(&mut app, scene.path, &[]);
    face_view(&mut app, camera, 4.0);
    app.world
        .resource_mut::<acacia_render::RenderTargetSettings>()
        .render_scale = scene.scale;
    let light = app.world.spawn();
    if scene.local {
        app.world.add_component(
            light,
            PointLight3D {
                intensity: 200.0,
                range: 10.0,
                casts_shadows: false,
                contact_shadows: enabled,
                ..Default::default()
            },
        );
    } else {
        app.world.add_component(
            light,
            DirectionalLight3D {
                intensity: 2.0,
                color: if scene.secondary { Vec3::X } else { Vec3::ONE },
                casts_shadows: false,
                contact_shadows: enabled,
                ..Default::default()
            },
        );
    }
    app.world.add_component(
        light,
        WorldTransform3D {
            position: FACE + Vec3::new(-2.0, 0.0, 2.0),
            rotation: Quat::from_rotation_y(3.0 * FRAC_PI_4),
            ..Default::default()
        },
    );
    if scene.secondary {
        let other = app.world.spawn();
        app.world.add_component(
            other,
            DirectionalLight3D {
                intensity: 2.0,
                color: Vec3::Y,
                casts_shadows: false,
                contact_shadows: enabled,
                ..Default::default()
            },
        );
        app.world.add_component(
            other,
            WorldTransform3D {
                rotation: Quat::from_rotation_y(-3.0 * FRAC_PI_4),
                ..Default::default()
            },
        );
    }
    if transparent {
        shadow_occluder(&mut app, FACE - Vec3::Z * 4.1, 8.0);
    }
    if let Some(length) = scene.zone_length {
        acacia_zone::Zones::install(&mut app.world);
        acacia_material::ZoneOverrides::register(&mut app.world);
        let binding = app
            .world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<acacia_material::ContactShadowOverride>()
            .unwrap();
        let zone = app.world.spawn();
        app.world.add_component(
            zone,
            acacia_zone::Zone3D {
                profile: loaded(
                    acacia_zone::ZoneProfile::new()
                        .with(
                            &binding,
                            acacia_material::ContactShadowOverride {
                                length: acacia_core::SettingOverride::set(length),
                                ..Default::default()
                            },
                        )
                        .unwrap(),
                ),
                ..Default::default()
            },
        );
    }
    if blocker {
        shadow_occluder(&mut app, FACE + Vec3::new(-0.8, 0.0, 0.8), 0.8);
    }
    let pixels = render(&mut app, &target, gpu);
    pixel(&pixels, SIZE / 2)
}

#[test]
fn contact_masks_shadow_without_maps_on_both_paths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 2] {
        for samples in [1, 4] {
            for scale in [1.0, 0.5] {
                for half in [false, true] {
                    for local in [false, true] {
                        let scene = Scene {
                            path,
                            samples,
                            scale,
                            half,
                            local,
                            secondary: false,
                            zone_length: None,
                        };
                        let lit = contact_pixel(&gpu, scene, false, true, false);
                        let contact = contact_pixel(&gpu, scene, true, true, false);
                        let open = contact_pixel(&gpu, scene, true, false, false);
                        assert_eq!(lit[3], 255, "{scene:?}: empty frame");
                        assert!(
                            lit[1] >= contact[1].saturating_add(32),
                            "{scene:?}: contact {contact:?}, disabled {lit:?}"
                        );
                        assert!(
                            open[1].abs_diff(lit[1]) <= 8,
                            "{scene:?}: unoccluded {open:?}, disabled {lit:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn transparent_receivers_do_not_sample_opaque_contact_masks() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 2] {
        let scene = Scene {
            path,
            samples: 1,
            scale: 1.0,
            half: false,
            local: false,
            secondary: false,
            zone_length: None,
        };
        let lit = contact_pixel(&gpu, scene, false, true, true);
        let contact = contact_pixel(&gpu, scene, true, true, true);
        assert_eq!(lit, contact, "transparent receiver on path {path}");
        assert!(lit[1] > 64, "transparent surface was not lit: {lit:?}");
    }
}

#[test]
fn a_contact_bit_occludes_only_its_own_light() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 2] {
        let scene = Scene {
            path,
            samples: 1,
            scale: 1.0,
            half: false,
            local: false,
            secondary: true,
            zone_length: None,
        };
        let lit = contact_pixel(&gpu, scene, false, true, false);
        let contact = contact_pixel(&gpu, scene, true, true, false);
        assert!(
            lit[0] >= contact[0].saturating_add(32),
            "red blocker: {lit:?} -> {contact:?}"
        );
        assert!(
            lit[1].abs_diff(contact[1]) <= 4,
            "green light must stay open: {lit:?} -> {contact:?}"
        );
    }
}

#[test]
fn zone_length_changes_the_contact_compute_for_each_view() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 2] {
        let scene = Scene {
            path,
            samples: 1,
            scale: 1.0,
            half: false,
            local: false,
            secondary: false,
            zone_length: None,
        };
        let lit = contact_pixel(&gpu, scene, false, true, false);
        let contact = contact_pixel(&gpu, scene, true, true, false);
        let disabled = contact_pixel(
            &gpu,
            Scene {
                zone_length: Some(0.0),
                ..scene
            },
            true,
            true,
            false,
        );
        let enabled = contact_pixel(
            &gpu,
            Scene {
                zone_length: Some(3.0),
                ..scene
            },
            true,
            true,
            false,
        );
        assert_eq!(disabled, lit, "zero zone length on path {path}");
        assert_eq!(enabled, contact, "restored zone length on path {path}");
        assert!(disabled[1] >= enabled[1].saturating_add(32));
    }
}
