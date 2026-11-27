use acacia_ecs::Entity;
use acacia_post::CameraEffectAvailability;
use acacia_render3d::{CameraEffects, CameraLens};

use super::{ViewportRenderer, ViewportViewMode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FollowedCameraEffects {
    source: Option<Entity>,
    lens: [u32; 5],
    effects: CameraEffects,
}

impl ViewportRenderer {
    pub fn follows_game_camera_effects(&self) -> bool {
        self.follow_game_camera_effects
    }

    pub fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        if self.follow_game_camera_effects != enabled {
            self.follow_game_camera_effects = enabled;
            self.sync_camera_effects();
        }
    }

    pub(super) fn sync_camera_effects(&mut self) {
        let source = (self.follow_game_camera_effects && self.view_mode == ViewportViewMode::D3)
            .then(|| self.active_camera3d())
            .flatten();
        let (source, lens, effects) = source.map_or(
            (None, CameraLens::default(), CameraEffects::NONE),
            |(entity, camera)| (Some(entity), camera.lens, camera.effects),
        );
        let state = FollowedCameraEffects {
            source,
            lens: [
                lens.sensor_height.to_bits(),
                lens.aperture.to_bits(),
                lens.focus_distance.to_bits(),
                lens.blade_count,
                lens.blade_rotation.to_bits(),
            ],
            effects,
        };
        if self.followed_camera_effects != Some(state) {
            self.followed_camera_effects = Some(state);
            self.invalidate_convergence();
        }
        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_render3d::Camera3D>(self.camera)
        {
            camera.lens = lens;
            camera.effects = effects;
        }
        self.app.world.insert_resource(CameraEffectAvailability {
            camera: self.camera,
            enabled: source.is_some(),
        });
    }
}
