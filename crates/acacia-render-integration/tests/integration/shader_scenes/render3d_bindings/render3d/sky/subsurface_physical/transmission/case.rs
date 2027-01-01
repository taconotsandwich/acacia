use acacia_app::App;
use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_material::{AcaciaSubsurfaceFeature, DiffusionProfile, MaterialStore, PbrMaterial};
use acacia_render::camera::ExposureMode;
use acacia_render::{AcaciaRenderer, RenderingPath};
use acacia_render3d::{Camera3D, CameraLens, MeshRenderer, ProjectionType};
use glam::{DVec3, Quat, Vec2, Vec3};

use acacia_shader_test_support::loaded;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Light {
    Directional,
    Point,
    Spot,
    Rect,
    Disc,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Front,
    Off,
    Back,
    Range,
    WrongSide,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Case {
    pub label: &'static str,
    pub light: Light,
    pub profile: DiffusionProfile,
    pub mask: f32,
    pub thickness: f32,
    pub base: [f32; 4],
    pub volume: Option<[u8; 4]>,
    pub ev100: f32,
    pub forward: bool,
    pub scale: f32,
    pub shadows: bool,
    pub contacts: bool,
    pub horizon: Option<f32>,
}
impl Default for Case {
    fn default() -> Self {
        Self {
            label: "baseline",
            light: Light::Directional,
            profile: acacia_material::engine::diffusion_profile_from_data(
                acacia_material::engine::DiffusionProfileData {
                    scatter_color: Vec3::new(1.0, 0.4, 0.15),
                    scatter_distance: 0.05,
                    transmission_tint: Vec3::new(0.8, 0.5, 0.25),
                    ior: 1.4,
                    thickness_range: Vec2::new(0.01, 0.02),
                },
            ),
            mask: 1.0,
            thickness: 0.25,
            base: [0.5, 0.5, 0.5, 1.0],
            volume: None,
            ev100: 11.0,
            forward: false,
            scale: 1.0,
            shadows: false,
            contacts: false,
            horizon: None,
        }
    }
}
impl Case {
    pub fn controls(self) -> [f64; 2] {
        let texture = self.volume.unwrap_or([255; 4]);
        [
            f64::from((self.mask * f32::from(texture[2]) / 255.0 * 255.0).round() / 255.0),
            f64::from((self.thickness * f32::from(texture[1]) / 255.0 * 127.0).round() / 127.0),
        ]
    }
    pub fn packed(self) -> [u8; 2] {
        let [mask, thickness] = self.controls();
        let code = ((mask * 255.0).round() as u16) * 128 + (thickness * 127.0).round() as u16;
        let bits = if code < 30720 {
            0x0400 + code
        } else {
            0x8400 + (code - 30720)
        };
        bits.to_le_bytes()
    }
    pub fn position(self, state: State) -> DVec3 {
        if let Some(offset) = self.horizon {
            return DVec3::new(2.0, 0.0, 3.0 + f64::from(offset));
        }
        let x = if self.light == Light::Spot { 1.0 } else { 0.0 };
        DVec3::new(
            x,
            0.0,
            if state == State::Front {
                1.0
            } else if state == State::Range {
                30.0
            } else {
                5.0
            },
        )
    }
    pub fn incident(self, point: DVec3, state: State) -> DVec3 {
        if self.light == Light::Directional {
            if state == State::Front { -DVec3::Z } else { DVec3::Z }
        } else {
            (self.position(state) - point).normalize()
        }
    }
}

pub(super) fn texture(pixel: [u8; 4]) -> acacia_loader::Handle<Texture> {
    loaded(acacia_image::engine::texture_new(
        1,
        1,
        ImageFormat::Rgba8,
        pixel.to_vec(),
        Vec::new(),
    ))
}

pub(super) fn setup(app: &mut App, state: State, case: Case) {
    let cameras: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<Camera3D>(e).is_some())
        .collect();
    assert_eq!(cameras.len(), 1);
    let mut camera = app.world.get_component_mut::<Camera3D>(cameras[0]).unwrap();
    camera.set_projection_type(ProjectionType::Orthographic {
        left: -1.0,
        right: 1.0,
        bottom: -1.0,
        top: 1.0,
    });
    let lens = camera.lens();
    camera.set_lens(CameraLens {
        near_clip: 0.1,
        far_clip: 10.0,
        ..lens
    });
    let mut exposure = camera.exposure();
    exposure.mode = Some(ExposureMode::Fixed);
    exposure.ev100 = case.ev100;
    camera.set_exposure(exposure);
    let ids: Vec<_> = app.world.resource::<MaterialStore>().iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 1);
    let mut store = app.world.resource_mut::<MaterialStore>();
    let material = store.get_mut::<PbrMaterial>(ids[0]).unwrap();
    material.set_subsurface(acacia_material::Subsurface {
        profile: Some(loaded(case.profile)),
        mask: case.mask,
        thickness: case.thickness,
        texture_asset: case.volume.map(texture),
    });
    material.set_base_color(acacia_core::Color::new(
        case.base[0],
        case.base[1],
        case.base[2],
        case.base[3],
    ));
    let meshes: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<MeshRenderer>(e).is_some())
        .collect();
    assert_eq!(meshes.len(), 1);
    app.world
        .get_component_mut::<MeshRenderer>(meshes[0])
        .unwrap()
        .set_shadow_casting_mode(acacia_core::ShadowCastingMode::Off);
    let lights: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<DirectionalLight3D>(e).is_some())
        .collect();
    assert_eq!(lights.len(), 1);
    assert!(app.world.despawn(lights[0]));
    let entity = app.world.spawn();
    let intensity = if state == State::Off { 0.0 } else { 10_000.0 };
    let front = state == State::Front || state == State::WrongSide;
    let rotation = if case.horizon.is_some() {
        Quat::from_rotation_arc(Vec3::Z, -Vec3::X)
    } else if front {
        Quat::IDENTITY
    } else {
        Quat::from_rotation_y(std::f32::consts::PI)
    };
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(case.position(state).as_vec3().to_script())
            .with_local_rotation(rotation.to_script())
            .to_world(),
    );
    match case.light {
        Light::Directional => {
            app.world.add_component(
                entity,
                DirectionalLight3D::default()
                    .with_intensity(intensity)
                    .unwrap()
                    .with_casts_shadows(case.shadows)
                    .with_contact_shadows(case.contacts),
            );
        }
        Light::Point => {
            app.world.register_component::<PointLight3D>("PointLight3D");
            app.world.add_component(
                entity,
                PointLight3D::default()
                    .with_intensity(intensity)
                    .unwrap()
                    .with_range(8.0)
                    .unwrap()
                    .with_casts_shadows(case.shadows)
                    .with_contact_shadows(case.contacts)
                    .with_shadow_resolution(256)
                    .unwrap(),
            );
        }
        Light::Spot => {
            app.world.register_component::<SpotLight3D>("SpotLight3D");
            app.world.add_component(
                entity,
                SpotLight3D::default()
                    .with_intensity(intensity)
                    .unwrap()
                    .with_range(8.0)
                    .unwrap()
                    .with_inner_angle(20.0_f32.to_radians())
                    .unwrap()
                    .with_outer_angle(40.0_f32.to_radians())
                    .unwrap()
                    .with_casts_shadows(case.shadows)
                    .with_contact_shadows(case.contacts)
                    .with_shadow_resolution(256)
                    .unwrap(),
            );
        }
        Light::Rect => {
            app.world.register_component::<RectLight>("RectLight");
            app.world.add_component(
                entity,
                RectLight::default()
                    .with_intensity(intensity)
                    .unwrap()
                    .with_size(Vector2::ONE)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_contact_shadows(false),
            );
        }
        Light::Disc => {
            app.world.register_component::<DiscLight>("DiscLight");
            app.world.add_component(
                entity,
                DiscLight::default()
                    .with_intensity(intensity)
                    .unwrap()
                    .with_radius(0.5)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_contact_shadows(false),
            );
        }
    }
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    pipeline.shape_for(Some(if case.forward {
        RenderingPath::Forward
    } else {
        RenderingPath::Deferred
    }));
    pipeline.set_feature_enabled("acacia::anti_aliasing", false);
    pipeline.set_feature_enabled("acacia::bloom", false);
    pipeline.add_feature(Box::new(AcaciaSubsurfaceFeature::new()));
}

#[test]
fn packed_fixture_controls_cross_finite_normal_boundary() {
    assert_eq!(Case::default().packed(), [0xa0, 0x8b], "original rendered-red payload");
    for (mask, thickness, bits) in [
        (0.0, 0.0, 0x0400_u16),
        (239.0 / 255.0, 1.0, 0x7bff),
        (240.0 / 255.0, 0.0, 0x8400),
        (1.0, 0.0, 0x8b80),
        (1.0, 1.0, 0x8bff),
    ] {
        assert_eq!(
            Case {
                mask,
                thickness,
                ..Default::default()
            }
            .packed(),
            bits.to_le_bytes()
        );
    }
}
