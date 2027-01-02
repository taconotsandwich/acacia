use acacia_core::engine::ToScript;
mod convergence;
mod lifecycle;
mod support;
mod zones;

use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{MutRef, WorldTransform3D};
use acacia_gpu::{GpuDevice, GpuTextureId, TexturePool, TextureStore};
use acacia_material::{CameraUniformBuffer, CameraUniforms};
use acacia_render::{
    CameraSourceKind, CurrentRenderZones, EnvironmentEffects, RenderTargetSettings, ViewHistoryStore, ViewKey,
    ViewShape, ViewTarget,
    camera::{CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace},
    engine::RhiRenderGraph,
};
use acacia_render3d::{CloudQuality, SceneCameraBuffer};
use glam::{
    Quat, Vec3, Vec4,
    camera::rh::{
        proj::directx::{orthographic, perspective},
        view::look_to_mat4,
    },
};

use crate::{VolumetricClouds, cloud_noise_upload::CloudNoiseState, cloud_render};

const RAW: [&str; 4] = ["cloud_transport", "cloud_background", "cloud_depth", "cloud_metadata"];
const HISTORY: [&str; 4] = [
    "cloud_history_surface",
    "cloud_history_background",
    "cloud_history_depth",
    "cloud_history_metadata",
];

#[derive(Clone, Copy)]
struct View {
    camera: Entity,
    target: u64,
    position: Vec3,
    direction: Vec3,
    span: f32,
    near: f32,
    far: f32,
    perspective: bool,
    layers: u32,
}

#[derive(Clone, Copy)]
struct Options {
    quality: CloudQuality,
    samples: u32,
    scale: f32,
    exposure: f32,
    size: (u32, u32),
    depths: [f32; 2],
    mode: u32,
    split: f32,
    capture: bool,
    clouds: bool,
    publish: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            quality: CloudQuality::High,
            samples: 1,
            scale: 1.0,
            exposure: 1.0,
            size: (16, 8),
            depths: [1.0; 2],
            mode: 1,
            split: 0.5,
            capture: false,
            clouds: true,
            publish: true,
        }
    }
}

struct Snapshot {
    raw: Option<[Vec<Vec4>; 4]>,
    resolved: Option<[Vec<Vec4>; 4]>,
    hdr: Vec<Vec4>,
    frame: u64,
    raw_size: Option<(u32, u32)>,
    resolved_size: Option<(u32, u32)>,
}

impl Snapshot {
    fn image(&self) -> &[Vec4] {
        &self.resolved.as_ref().or(self.raw.as_ref()).unwrap()[0]
    }
    fn skipped(&self) -> usize {
        self.raw
            .as_ref()
            .map_or(0, |raw| raw[3].iter().filter(|sample| sample.w == -1.0).count())
    }
    fn complete(&self) {
        if let Some(fields) = &self.resolved {
            assert!(fields.iter().flatten().all(|pixel| pixel.is_finite()));
            assert!(
                fields[3].iter().all(|pixel| pixel.w != -1.0),
                "uncomputed raw cells cannot be published as history"
            );
        }
    }
}

struct Fixture {
    scene: super::cloud_depth::Fixture,
    history: ViewHistoryStore,
    pool: TexturePool,
}

impl Fixture {
    fn new(gpu: &GpuDevice, coverage: f32, injected_noise: bool) -> Self {
        let mut app = super::app(gpu);
        acacia_zone::engine::install_zones(&mut app.world);
        super::sky::add_view(&mut app, gpu);
        let camera_buffer = app.world.resource::<CameraUniformBuffer>().buffer;
        app.world.insert_resource(SceneCameraBuffer(camera_buffer));
        let camera = app.world.spawn();
        super::sky_view::set_output(&mut app, Some(camera), 1.0);
        let cloud = app.world.spawn();
        app.world.insert(
            cloud,
            VolumetricClouds {
                coverage: 0.0,
                bottom_altitude: 1000.0,
                thickness: 2000.0,
                cloud_type: 1.0,
                extinction: 0.0003,
                scattering_albedo: 0.0,
                ..Default::default()
            },
        );
        app.update();
        assert!(
            app.world.resource::<CloudNoiseState>().textures.is_none(),
            "fixture must begin without any positive field/noise upload"
        );
        app.world.get_component_mut::<VolumetricClouds>(cloud).unwrap().coverage = coverage;
        if injected_noise {
            super::clouds::noise(&mut app, gpu, [255; 2]);
        }
        app.world
            .insert_resource(acacia_app::engine::TimeState::new().into_time());
        Self {
            scene: super::cloud_depth::Fixture::with_app(gpu, app, camera, cloud),
            history: ViewHistoryStore::default(),
            pool: TexturePool::new(),
        }
    }

    fn view(&self, target: u64) -> View {
        View {
            camera: self.scene.camera,
            target,
            position: Vec3::new(2500.0, 0.0, 0.0),
            direction: Vec3::Y,
            span: 4000.0,
            near: 0.1,
            far: 100_000.0,
            perspective: false,
            layers: u32::MAX,
        }
    }

    fn clouds(&mut self) -> MutRef<'_, VolumetricClouds> {
        self.scene
            .app
            .world
            .get_component_mut::<VolumetricClouds>(self.scene.cloud)
            .unwrap()
    }

    fn weather(&mut self, image: acacia_image::Texture) -> acacia_loader::Handle<acacia_image::Texture> {
        let mut server = self
            .scene
            .app
            .world
            .remove_resource::<acacia_loader::AssetServer>()
            .unwrap_or_default();
        server.register_loader(super::clouds::WeatherLoader);
        let id = acacia_core::AssetId::new();
        let handle = server.load_from_bytes::<acacia_image::Texture>(id, &[255; 4]);
        assert!(acacia_loader::engine::handle_reload_with(&handle, image));
        self.clouds().weather_map = id;
        self.scene.app.world.insert_resource(server);
        handle
    }

    fn finish_frame(&mut self) {
        self.history.end_frame(&mut self.pool);
    }

    fn frame(&mut self, gpu: &GpuDevice, view: View, options: Options) -> Snapshot {
        let image = self.render(gpu, view, options);
        self.finish_frame();
        image
    }

    fn render(&mut self, gpu: &GpuDevice, view: View, options: Options) -> Snapshot {
        let render_size = (
            ((options.size.0 as f32 * options.scale).round() as u32).max(1),
            ((options.size.1 as f32 * options.scale).round() as u32).max(1),
        );
        let up = if view.direction.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
        let matrix = look_to_mat4(view.position, view.direction, up);
        let (near, far) = (view.near, view.far);
        let projection = if view.perspective {
            perspective(1.0, options.size.0 as f32 / options.size.1 as f32, near, far)
        } else {
            orthographic(
                -view.span * 0.5,
                view.span * 0.5,
                -view.span * options.size.1 as f32 / options.size.0 as f32 * 0.5,
                view.span * options.size.1 as f32 / options.size.0 as f32 * 0.5,
                near,
                far,
            )
        };
        let vp = projection * matrix;
        let key = ViewKey {
            camera: Some(view.camera),
            kind: Some(CameraSourceKind::Camera3D),
            target: ViewTarget::Texture(view.target),
        };
        let history = self.history.begin(
            key,
            ViewShape {
                render_size,
                output_size: options.size,
                renderer: None,
            },
            Some(vp),
            &mut self.pool,
        );
        let frame = history.frame_index();
        let previous = history.previous_view_projection().unwrap_or(vp);
        let app = &mut self.scene.app;
        app.world.insert(
            view.camera,
            acacia_ecs::Transform3D::identity()
                .with_local_position(view.position.to_script())
                .to_world(),
        );
        super::sky_view::set_output(app, Some(view.camera), options.exposure);
        {
            let mut output = app.world.resource_mut::<CurrentRenderCameraOutput>();
            output.capture = options.capture;
            if !options.clouds {
                output.environment_effects = output.environment_effects & !EnvironmentEffects::CLOUDS;
            }
        }
        acacia_zone::engine::prepare_zones(&mut app.world);
        let query = acacia_zone::ZoneQuery::Query3D(
            acacia_zone::engine::query_zones_3d(
                &app.world,
                view.position,
                acacia_zone::ZoneLayerMask::new(view.layers),
            )
            .unwrap(),
        );
        app.world.insert_resource(CurrentRenderZones { query, anchor: None });
        let mut current = CurrentRenderView::new(
            Some(view.camera),
            RenderViewSpace::World3D,
            vp,
            Quat::IDENTITY,
            Some(view.target),
        );
        current.previous_view_projection = previous;
        app.world.insert_resource(current);
        app.world.insert_resource(history);
        let uniforms = CameraUniforms {
            view: matrix.to_cols_array_2d(),
            proj: projection.to_cols_array_2d(),
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            camera_position: view.position.to_array(),
            near,
            far,
            frame_index: frame as u32,
            _pad_before_vec3: [0.0; 2],
            _padding: [0.0; 3],
            pre_exposure: options.exposure,
            unjittered_view_proj: vp.to_cols_array_2d(),
            prev_view_proj: previous.to_cols_array_2d(),
            jitter: [0.0; 2],
            prev_jitter: [0.0; 2],
        };
        super::sky::write_camera(app, gpu, &uniforms);
        let settings = RenderTargetSettings {
            sample_count: options.samples,
            ..Default::default()
        };
        app.world.insert_resource(settings);
        cloud_render::prepare(&mut app.world);
        let scene = self.scene.scene(gpu, options.samples);
        let params = super::cloud_depth::SceneDepth {
            depths: options.depths,
            split: render_size.0 as f32 * options.split,
            mode: options.mode,
        };
        gpu.write_buffer(&self.scene.params, 0, bytemuck::bytes_of(&params))
            .unwrap();
        let group = self.scene.group.clone();
        let app = &mut self.scene.app;
        let mut graph = RhiRenderGraph::frame_scoped(render_size.0, render_size.1);
        graph.set_native_output_rect(0, 0, options.size.0, options.size.1);
        graph.set_sample_count(options.samples);
        graph.set_color_load();
        graph.set_depth_clear(true);
        graph.add_pass("scene", |builder| {
            builder.write_color("hdr", settings.hdr_format);
            builder.write_depth("depth", settings.depth_format);
            builder.set_execute(move |context, _| {
                context.pass().set_pipeline(&scene);
                context.pass().set_bind_group(0, &group, &[]);
                context.pass().draw(0..3, 0..1);
            });
        });
        cloud_render::build_march(&mut graph, &app.world, options.quality);
        cloud_render::build_composite(&mut graph, &app.world);
        assert_eq!(app.world.resource::<CurrentRenderView>().jitter, glam::Vec2::ZERO);
        assert!(!app.world.resource::<CurrentRenderCameraOutput>().jitters);
        assert!(!app.world.resource::<CurrentRenderCameraOutput>().motion_vectors);
        let has_clouds = graph.has_resource(RAW[0]);
        if has_clouds {
            for name in RAW {
                graph.keep_texture(name);
            }
        }
        graph.set_output("hdr");
        graph.keep_texture("hdr");
        super::execute(app, gpu, &mut graph, &mut self.pool);
        let kept = graph.take_kept_textures();
        let find = |name: &str| kept.iter().find(|(key, _)| key == name).map(|(_, handle)| *handle);
        let raw = has_clouds.then(|| RAW.map(|name| read(app, gpu, find(name).unwrap())));
        let resolved = find(HISTORY[0]).map(|_| HISTORY.map(|name| read(app, gpu, find(name).unwrap())));
        let size = |name| {
            find(name).map(|handle| {
                let textures = app.world.resource::<TextureStore>();
                let size = textures.texture(handle).unwrap().size();
                (size.width, size.height)
            })
        };
        let snapshot = Snapshot {
            raw,
            resolved,
            hdr: read(app, gpu, find("hdr").unwrap()),
            frame,
            raw_size: size(RAW[0]),
            resolved_size: size(HISTORY[0]),
        };
        let (retained, temporary): (Vec<_>, Vec<_>) = kept
            .into_iter()
            .partition(|(name, _)| options.publish && HISTORY.contains(&name.as_str()));
        self.history.keep(key, retained, &mut self.pool);
        for (_, handle) in temporary {
            self.pool.release(handle);
        }
        snapshot.complete();
        snapshot
    }
}

fn read(app: &App, gpu: &GpuDevice, handle: GpuTextureId) -> Vec<Vec4> {
    let textures = app.world.resource::<TextureStore>();
    let texture = textures.texture(handle).unwrap();
    super::read_texture_rgba(gpu, texture, 0, texture.size())
}

#[track_caller]
fn same_image(a: &[Vec4], b: &[Vec4], tolerance: f32) {
    assert_eq!(a.len(), b.len());
    let error = a
        .iter()
        .zip(b)
        .map(|(a, b)| (*a - *b).abs().max_element())
        .fold(0.0, f32::max);
    assert!(
        error <= tolerance,
        "cloud image error {error} exceeds {tolerance}; worst_index_actual_reference={:?}",
        a.iter()
            .zip(b)
            .enumerate()
            .find(|(_, (a, b))| (**a - **b).abs().max_element() == error)
            .map(|(index, (a, b))| (index, *a, *b))
    );
}
