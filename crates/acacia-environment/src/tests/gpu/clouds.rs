use acacia_app::{App, Time};
use acacia_core::{AssetId, Entity};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{api::Extent3d, BufferStore, GpuDevice, TexturePool, TextureStore};
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::AtmosphereLight;
use acacia_loader::{AssetError, AssetLoader, AssetServer, LoadContext};
use acacia_material::{CameraUniformBuffer, CameraUniforms};
use acacia_render::RenderGraph;
use acacia_render3d::SceneCameraBuffer;
use glam::camera::rh::{proj::directx::orthographic, view::look_to_mat4};
use glam::{Vec2, Vec3, Vec4};

use super::sky_view::{set_output, spawn_light, sun};
use crate::cloud_noise_upload::{upload_volume, CloudNoiseState};
use crate::{cloud_render, VolumetricClouds};

const SIZE: Extent3d = Extent3d {
    width: 1,
    height: 1,
    depth_or_array_layers: 1,
};

pub(super) struct WeatherLoader;

pub(super) fn weather(bytes: &[u8]) -> Texture {
    Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: bytes.to_vec(),
        mips: Vec::new(),
    }
}

impl AssetLoader for WeatherLoader {
    type Asset = Texture;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Texture, AssetError> {
        Ok(weather(bytes))
    }
    fn extensions(&self) -> &[&str] {
        &[]
    }
}

pub(super) fn noise(app: &mut App, gpu: &GpuDevice, red: [u8; 2]) {
    let base: Vec<u8> = (0..8).flat_map(|i| [red[i % 2], 0, 0, 0]).collect();
    let base = upload_volume(gpu, 2, &base).unwrap();
    let detail = upload_volume(gpu, 1, &[0; 4]).unwrap();
    app.world.resource_mut::<CloudNoiseState>().textures = Some([base, detail]);
}

pub(super) fn aim(app: &mut App, gpu: &GpuDevice, entity: Entity, position: Vec3, direction: Vec3) {
    app.world.insert(
        entity,
        GlobalTransform3D {
            position,
            ..GlobalTransform3D::identity()
        },
    );
    let up = if direction.y.abs() > 0.9 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let view = look_to_mat4(position, direction, up);
    let (near, far) = (0.1, 100_000.0);
    let proj = orthographic(-1.0, 1.0, -1.0, 1.0, near, far);
    let view_proj = proj * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: position.to_array(),
        near,
        far,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: view_proj.to_cols_array_2d(),
        prev_view_proj: view_proj.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    };
    let handle = app.world.resource::<CameraUniformBuffer>().buffer;
    gpu.write_buffer(
        app.world.resource::<BufferStore>().get(handle).unwrap(),
        0,
        bytemuck::bytes_of(&uniforms),
    )
    .unwrap();
}

fn transport(app: &mut App, gpu: &GpuDevice) -> Option<Vec4> {
    cloud_render::prepare(&mut app.world);
    let mut graph = RenderGraph::frame_scoped(1, 1);
    graph.set_depth_clear(true);
    graph.add_pass("scene_depth", |builder| {
        builder.write_depth("depth", acacia_gpu::api::TextureFormat::Depth32Float);
    });
    cloud_render::build_march(&mut graph, &app.world, 1.0);
    if !graph.has_resource(cloud_render::TRANSPORT) {
        return None;
    }
    graph.set_output("cloud_transport");
    for name in [
        cloud_render::TRANSPORT,
        cloud_render::BACKGROUND,
        cloud_render::DEPTH,
    ] {
        graph.keep_texture(name);
    }
    super::execute(app, gpu, &mut graph, &mut TexturePool::new());
    let kept = graph.take_kept_textures();
    let handle = kept
        .iter()
        .find(|(name, _)| name == "cloud_transport")
        .unwrap()
        .1;
    let textures = app.world.resource::<TextureStore>();
    let result = super::read_texture_rgba(gpu, textures.texture(handle).unwrap(), 0, SIZE)[0];
    drop(textures);
    let textures = app.world.resource_mut::<TextureStore>();
    for (_, handle) in kept {
        textures.release(handle).unwrap();
    }
    Some(result)
}

fn assert_transport(actual: Vec4, expected: Vec4, tolerance: f32) {
    let error = (actual - expected).abs().max_element();
    assert!(
        actual.is_finite() && error <= tolerance,
        "cloud transport {actual:?}, expected {expected:?}, error {error}"
    );
}

pub(super) fn fixture(gpu: &GpuDevice) -> (App, Entity, Entity, VolumetricClouds) {
    let mut app = super::app(gpu);
    super::sky::add_view(&mut app, gpu);
    let handle = app.world.resource::<CameraUniformBuffer>().buffer;
    app.world.insert_resource(SceneCameraBuffer(handle));
    let camera = app.world.spawn();
    set_output(&mut app, Some(camera), 1.0);
    let cloud = app.world.spawn();
    let uniform = VolumetricClouds {
        bottom_altitude: 1000.0,
        thickness: 2000.0,
        coverage: 1.0,
        cloud_type: 1.0,
        extinction: 1.0e-5,
        scattering_albedo: 0.0,
        ..Default::default()
    };
    app.world.insert(cloud, uniform.clone());
    app.update();
    noise(&mut app, gpu, [255; 2]);
    (app, camera, cloud, uniform)
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let (mut app, camera, cloud, uniform) = fixture(gpu);
    let inside = Vec3::new(2500.0, 1500.0, 0.0);
    aim(&mut app, gpu, camera, inside, Vec3::X);
    let opaque = transport(&mut app, gpu).unwrap();
    // A uniform 100 km path at 1e-5 / m has unit optical depth.
    assert_transport(opaque, Vec4::new(0.0, 0.0, 0.0, (-1.0f32).exp()), 0.0005);
    for altitude in [0.0, 4000.0] {
        aim(
            &mut app,
            gpu,
            camera,
            Vec3::new(0.0, altitude, 0.0),
            Vec3::X,
        );
        assert_transport(transport(&mut app, gpu).unwrap(), Vec4::W, 0.0);
    }
    aim(&mut app, gpu, camera, inside, Vec3::X);
    app.world
        .set_component_enabled::<VolumetricClouds>(cloud, false);
    assert!(transport(&mut app, gpu).is_none());
    app.world
        .set_component_enabled::<VolumetricClouds>(cloud, true);
    assert_eq!(transport(&mut app, gpu), Some(opaque));
    for extinction in [0.0, f32::NAN] {
        app.world
            .get_component_mut::<VolumetricClouds>(cloud)
            .unwrap()
            .extinction = extinction;
        assert!(transport(&mut app, gpu).is_none());
    }
    app.world.insert(cloud, uniform.clone());

    let mut server = AssetServer::new();
    server.register_loader(WeatherLoader);
    let id = AssetId::new();
    let map = server.load_from_bytes::<Texture>(id, &[0, 255, 255, 255]);
    app.world.insert_resource(server);
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .weather_map = id;
    assert_transport(transport(&mut app, gpu).unwrap(), Vec4::W, 0.0);
    assert!(map.reload_with(weather(&[255; 4])));
    assert_eq!(transport(&mut app, gpu), Some(opaque));
    noise(&mut app, gpu, [128; 2]);
    assert!(map.reload_with(weather(&[128, 255, 255, 255])));
    let coverage = 128.0f32 / 255.0;
    let density = (coverage - (1.0 - coverage) * 0.75) / coverage;
    assert_transport(
        transport(&mut app, gpu).unwrap(),
        Vec4::new(0.0, 0.0, 0.0, (-density).exp()),
        0.001,
    );
    assert!(map.reload_with(weather(&[128, 0, 255, 255])));
    let t = (0.25f32 - 0.35 * 0.65) / (0.35 - 0.35 * 0.65);
    let profile = 1.0 - t * t * (3.0 - 2.0 * t);
    assert_transport(
        transport(&mut app, gpu).unwrap(),
        Vec4::new(0.0, 0.0, 0.0, (-density * profile).exp()),
        0.001,
    );
    assert!(map.reload_with(weather(&[])));
    assert!(
        transport(&mut app, gpu).is_none(),
        "bad reload cannot reuse stale weather"
    );
    assert!(map.reload_with(weather(&[255; 4])));
    assert!(transport(&mut app, gpu).is_some());
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .weather_map = AssetId::new();
    assert!(
        transport(&mut app, gpu).is_none(),
        "unloaded weather cannot reuse the old map"
    );
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.001,
            wind: Vec2::new(1000.0, 0.0),
            ..uniform.clone()
        },
    );
    noise(&mut app, gpu, [0, 255]);
    aim(&mut app, gpu, camera, Vec3::new(2500.0, 0.0, 0.0), Vec3::Y);
    app.world.insert_resource(Time::new());
    let before = transport(&mut app, gpu).unwrap();
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(5.0);
    let moved = transport(&mut app, gpu).unwrap();
    assert!(
        before.w - moved.w > 0.5,
        "wind must advect the density: {before:?} to {moved:?}"
    );
    app.world.insert_resource(Time::new());
    assert_eq!(transport(&mut app, gpu), Some(before));

    noise(&mut app, gpu, [255; 2]);
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.001,
            scattering_albedo: 0.9,
            ..uniform
        },
    );
    let primary = spawn_light(
        &mut app,
        sun(AtmosphereLight::Primary, Vec3::ONE, 10.0),
        Vec3::Y,
    );
    let lit = transport(&mut app, gpu).unwrap();
    assert!(
        lit.truncate().min_element() > 0.01,
        "selected sunlight must scatter: {lit:?}"
    );
    set_output(&mut app, Some(camera), 0.5);
    let exposed = transport(&mut app, gpu).unwrap();
    assert_transport(exposed, (lit.truncate() * 0.5).extend(lit.w), 0.002);
    set_output(&mut app, Some(camera), 1.0);
    app.world
        .set_component_enabled::<acacia_light3d::DirectionalLight3D>(primary, false);
    let secondary = spawn_light(
        &mut app,
        sun(AtmosphereLight::Secondary, Vec3::splat(0.5), 10.0),
        Vec3::Y,
    );
    let moon = transport(&mut app, gpu).unwrap();
    assert_transport(moon, (lit.truncate() * 0.5).extend(lit.w), 0.002);
    app.world
        .set_component_enabled::<acacia_light3d::DirectionalLight3D>(primary, true);
    let both = transport(&mut app, gpu).unwrap();
    assert_transport(
        both,
        (lit.truncate() + moon.truncate()).extend(lit.w),
        0.003,
    );
    app.world
        .remove::<acacia_light3d::DirectionalLight3D>(secondary);
    app.world.remove::<VolumetricClouds>(cloud);
    assert!(
        transport(&mut app, gpu).is_none(),
        "removal cannot retain old clouds"
    );
}

pub(super) fn qualify_ambient(gpu: &GpuDevice) {
    use acacia_gpu::api::{BufferDescriptor, BufferUsages};
    use acacia_light3d::{EnvironmentLighting, IblPrefilteredEnv};
    let (mut app, camera, cloud, _) = fixture(gpu);
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .scattering_albedo = 0.9;
    let sh = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("cloud ambient test"),
            size: 9 * 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut coefficients = [[0.0f32; 4]; 9];
    coefficients[0] = [0.2, 0.3, 0.5, 0.0];
    coefficients[1] = [0.1, 0.1, 0.1, 0.0];
    gpu.write_buffer(&sh, 0, bytemuck::cast_slice(&coefficients))
        .unwrap();
    app.world.insert_resource(EnvironmentLighting {
        cube: IblPrefilteredEnv::new_empty(gpu).unwrap(),
        sh,
        version: 1,
    });
    let transmission = (-1.0f32).exp();
    let scatter = 0.9 * (1.0 - transmission);
    let position = Vec3::new(2500.0, 1500.0, 0.0);
    for direction in [Vec3::X, Vec3::NEG_X] {
        aim(&mut app, gpu, camera, position, direction);
        // The folded L1 coefficient is deconvolved by 3/2, then the two
        // HG lobes contribute their weighted first moment, 0.47.
        let source = Vec3::new(0.2, 0.3, 0.5) + Vec3::splat(0.1 * 1.5 * 0.47 * direction.x);
        let actual = transport(&mut app, gpu).unwrap();
        eprintln!("cloud SH {direction:?}: {actual:?}");
        assert_transport(actual, (source * scatter).extend(transmission), 0.001);
        set_output(&mut app, Some(camera), 0.5);
        assert_transport(
            transport(&mut app, gpu).unwrap(),
            (source * scatter * 0.5).extend(transmission),
            0.001,
        );
        set_output(&mut app, Some(camera), 1.0);
    }
    app.world.remove_resource::<EnvironmentLighting>();
    assert_transport(
        transport(&mut app, gpu).unwrap(),
        Vec4::new(0.0, 0.0, 0.0, transmission),
        0.0005,
    );
}

pub(super) fn qualify_multiple(gpu: &GpuDevice) {
    let (mut app, camera, cloud, _) = fixture(gpu);
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .scattering_albedo = 0.9;
    aim(
        &mut app,
        gpu,
        camera,
        Vec3::new(2500.0, 1500.0, 0.0),
        Vec3::X,
    );
    spawn_light(
        &mut app,
        sun(AtmosphereLight::Primary, Vec3::ONE, 10.0),
        Vec3::Y,
    );
    let actual = transport(&mut app, gpu).unwrap();
    let phase = |g: f32| (1.0 - g * g) / (4.0 * std::f32::consts::PI * (1.0 + g * g).powf(1.5));
    // Even a completely unattenuated sun cannot exceed this first-order
    // contribution. Higher scattering orders must fill in the cloud.
    let first_order_bound =
        10.0 * (0.2 * phase(-0.25) + 0.8 * phase(0.65)) * 0.9 * (1.0 - (-1.0f32).exp());
    eprintln!("cloud multiple scattering {actual:?}, first-order bound {first_order_bound}");
    assert!(actual.truncate().min_element() > first_order_bound * 1.2);
    assert!((actual.w - (-1.0f32).exp()).abs() < 0.0005);
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .scattering_albedo = 0.0;
    assert_transport(
        transport(&mut app, gpu).unwrap(),
        Vec4::new(0.0, 0.0, 0.0, (-1.0f32).exp()),
        0.0005,
    );
}
