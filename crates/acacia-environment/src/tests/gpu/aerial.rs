use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{api::Extent3d, BufferStore, GpuDevice, TexturePool};
use acacia_light3d::AtmosphereLight;
use acacia_material::{CameraUniformBuffer, CameraUniforms};
use acacia_render::{EnvironmentEffects, RenderGraph};
use acacia_render3d::EnvironmentPasses;
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_to_mat4;
use glam::{DMat3, DMat4, Mat4, Vec3};

use super::sky_view::{set_output, spawn_light, sun, towards};
use super::{execute, read_table, reference, render};
use crate::atmosphere_luts::{prepare_sky_view, AtmosphereLuts, MULTISCATTERING_SIZE};
use crate::Atmosphere;

const LUMINANCE: &str = "atmosphere_aerial_luminance";
const TRANSMISSION: &str = "atmosphere_aerial_transmittance";
const SIDE: u32 = 32;
const FAR: f32 = 100_000.0;

fn camera(app: &mut App, gpu: &GpuDevice, altitude: f32, ortho: bool) -> (Mat4, DMat4) {
    let position = Vec3::new(300.0, altitude, -70.0);
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        GlobalTransform3D {
            position,
            ..Default::default()
        },
    );
    set_output(app, Some(entity), 1.0e-4);
    let view = look_to_mat4(position, Vec3::new(0.0, 0.1, 1.0).normalize(), Vec3::Y);
    let mut projection = if ortho {
        orthographic(-100.0, 100.0, -80.0, 80.0, 0.1, FAR)
    } else {
        perspective(1.2, 1.3, 0.1, FAR)
    };
    let unjittered_view_proj = (projection * view).to_cols_array_2d();
    // A noncentral projection verifies that the volume follows jittered rays.
    if ortho {
        projection.w_axis.x += 0.03;
        projection.w_axis.y -= 0.02;
    } else {
        projection.z_axis.x += 0.03;
        projection.z_axis.y -= 0.02;
    }
    let view_proj = projection * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: projection.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: position.to_array(),
        near: 0.1,
        far: FAR,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0e-4,
        unjittered_view_proj,
        prev_view_proj: unjittered_view_proj,
        jitter: if ortho { [0.03, -0.02] } else { [-0.03, 0.02] },
        prev_jitter: if ortho { [0.03, -0.02] } else { [-0.03, 0.02] },
    };
    let handle = app.world.resource::<CameraUniformBuffer>().buffer;
    gpu.write_buffer(
        app.world.resource::<BufferStore>().get(handle).unwrap(),
        0,
        bytemuck::bytes_of(&uniforms),
    )
    .unwrap();
    let rotation = DMat4::from_mat3(DMat3::from_mat4(view.as_dmat4()));
    (view, (projection.as_dmat4() * rotation).inverse())
}

fn volume(app: &mut App, gpu: &GpuDevice, slices: u32) -> Option<[Vec<Vec3>; 2]> {
    render(app, gpu);
    prepare_sky_view(&mut app.world);
    let passes = Arc::clone(&app.world.resource::<EnvironmentPasses>().0);
    let mut graph = RenderGraph::frame_scoped(64, 48);
    if !passes.build_aerial(&mut graph, &app.world, slices) {
        return None;
    }
    graph.keep_texture(LUMINANCE);
    graph.keep_texture(TRANSMISSION);
    execute(app, gpu, &mut graph, &mut TexturePool::new());
    let kept = graph.take_kept_textures();
    Some([LUMINANCE, TRANSMISSION].map(|name| {
        let handle = kept.iter().find(|(held, _)| held == name).unwrap().1;
        read_table(
            app,
            gpu,
            handle,
            Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: slices,
            },
        )
    }))
}

pub(super) fn qualify(gpu: &GpuDevice) {
    for (altitude, ortho) in [(100.0, false), (20_000.0, false), (100.0, true)] {
        let mut app = super::app(gpu);
        super::sky::add_view(&mut app, gpu);
        let (view_matrix, inverse_rotation_projection) = camera(&mut app, gpu, altitude, ortho);
        assert!(volume(&mut app, gpu, 8).is_none(), "absent atmosphere");
        let atmosphere = Atmosphere::default();
        let entity = app.world.spawn();
        app.world.insert(entity, atmosphere.clone());
        spawn_light(
            &mut app,
            sun(AtmosphereLight::Primary, Vec3::ONE, 100_000.0),
            towards(15.0, 30.0),
        );
        spawn_light(
            &mut app,
            sun(AtmosphereLight::Secondary, Vec3::new(0.7, 0.8, 1.0), 40.0),
            towards(-3.0, 210.0),
        );
        for slices in [1, 8, 32] {
            let [luminance, transmission] =
                volume(&mut app, gpu, slices).expect("the view builds aerial perspective");
            let luts = app.world.resource::<AtmosphereLuts>();
            let view = luts.view().unwrap();
            let multiple = read_table(&app, gpu, luts.textures().unwrap()[1], MULTISCATTERING_SIZE);
            let mut worst_l = 0.0_f32;
            let mut worst_t = 0.0_f32;
            for z in [0, slices / 2, slices - 1] {
                let unit = if slices == 1 {
                    1.0
                } else {
                    z as f32 / (slices - 1) as f32
                };
                for y in [0, 16, 31] {
                    for x in [0, 7, 16, 31] {
                        let ndc = glam::DVec4::new(
                            2.0 * (x as f64 + 0.5) / 32.0 - 1.0,
                            1.0 - 2.0 * (y as f64 + 0.5) / 32.0,
                            1.0,
                            1.0,
                        );
                        let far_h = inverse_rotation_projection * ndc;
                        let near_h =
                            inverse_rotation_projection * glam::DVec4::new(ndc.x, ndc.y, 0.0, 1.0);
                        let near = near_h.truncate() / near_h.w;
                        let ray = if ortho {
                            (far_h.truncate() / far_h.w - near).normalize().as_vec3()
                        } else {
                            far_h.truncate().normalize().as_vec3()
                        };
                        let mut sample_view = view;
                        if ortho {
                            sample_view.radius += (near.y as f32 - ray.y * 0.1) * 0.001;
                        }
                        let length = FAR * unit * unit
                            / (view_matrix.transform_vector3(ray).z).abs()
                            * 0.001;
                        let (expected_l, expected_t) = reference::segment(
                            &atmosphere.medium(),
                            &sample_view,
                            &multiple,
                            [32, 32],
                            ray,
                            length,
                        );
                        let index = ((z * SIDE + y) * SIDE + x) as usize;
                        let error_l = ((luminance[index] - expected_l).abs()
                            / expected_l.max(Vec3::splat(0.001)))
                        .max_element();
                        let error_t = (transmission[index] - expected_t).abs().max_element();
                        assert!(error_l.is_finite() && error_t.is_finite());
                        worst_l = worst_l.max(error_l);
                        worst_t = worst_t.max(error_t);
                        if slices > 1 && z == 0 {
                            assert_eq!(luminance[index], Vec3::ZERO);
                            assert_eq!(transmission[index], Vec3::ONE);
                        }
                    }
                }
            }
            eprintln!("aerial altitude={altitude} ortho={ortho} slices={slices}: luminance error={worst_l}, transmission error={worst_t}");
            assert!(worst_l <= 0.004);
            assert!(worst_t <= 0.001);
        }
        assert!(volume(&mut app, gpu, 0).is_none(), "empty quality");
        assert!(volume(&mut app, gpu, 129).is_none(), "quality above limit");
        let camera = app
            .world
            .remove_resource::<acacia_render::CurrentRenderCamera>()
            .unwrap();
        assert!(volume(&mut app, gpu, 8).is_none(), "missing camera");
        app.world.insert_resource(camera);
        app.world
            .resource_mut::<acacia_render::camera::CurrentRenderCameraOutput>()
            .environment_effects = EnvironmentEffects::SKY;
        assert!(volume(&mut app, gpu, 8).is_none(), "fog excluded by camera");
        app.world
            .resource_mut::<acacia_render::camera::CurrentRenderCameraOutput>()
            .environment_effects = EnvironmentEffects::ALL;
        app.world.remove::<Atmosphere>(entity);
        assert!(volume(&mut app, gpu, 8).is_none(), "atmosphere removed");
    }
}
