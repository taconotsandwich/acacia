//! What a water surface shows of the scene under it: a box in its shallows,
//! a deep one only through water that neither absorbs nor scatters, both
//! raised by the bend of the view into the water, and a floor just under it
//! all but as it shows dry.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_water::WaterSurface;
use glam::Vec3;

use super::{Scene, WIDTH, reddish, spawn_box};

/// Where the sunk box waits, behind the camera, while a check draws its own.
const AWAY: Vec3 = Vec3::new(0.0, 0.0, -10_000.0);
/// The rest height that leaves every box above the water.
const DRY: f32 = -100.0;

impl Scene {
    /// Calm and under a wind, a box 1.5 m under the surface shows red
    /// through it.
    pub(super) fn shows_its_shallows(&mut self, case: &str) {
        let shallow = self.swap_box(Vec3::new(0.0, -4.5, 25.0), Vec3::splat(6.0));
        for wind_speed in [0.0, 8.0] {
            self.set_wind(wind_speed);
            let red = count(&self.render(), reddish);
            assert!(
                red > 20,
                "{case}, wind {wind_speed} m/s: only {red} pixels of the box 1.5 m under"
            );
        }
        self.restore_box(shallow);
    }

    /// What hides the box 30 m under is the water's absorption and
    /// scattering: without them it shows.
    pub(super) fn absorbs_with_depth(&mut self, case: &str) {
        self.set_wind(0.0);
        self.set_optics(Vec3::ZERO, Vec3::ZERO);
        let red = count(&self.render(), reddish);
        self.set_optics_default();
        assert!(red > 20, "{case}: only {red} pixels of the box 30 m under clear water");
    }

    /// Under calm, clear water a box shows higher in the view than it does
    /// dry, as the water bends the view toward its normal.
    pub(super) fn refracts_what_lies_under_it(&mut self, case: &str) {
        let shallow = self.swap_box(Vec3::new(0.0, -4.5, 25.0), Vec3::splat(6.0));
        self.set_wind(0.0);
        self.set_optics(Vec3::ZERO, Vec3::ZERO);
        let wet = red_row(&self.render());
        self.set_rest_height(DRY);
        let dry = red_row(&self.render());
        self.set_rest_height(0.0);
        self.set_optics_default();
        self.restore_box(shallow);
        let (Some(wet), Some(dry)) = (wet, dry) else {
            panic!("{case}: no box to compare, wet on row {wet:?}, dry on row {dry:?}");
        };
        assert!(
            wet + 1.0 <= dry,
            "{case}: the box shows on row {wet} under water and on row {dry} dry"
        );
    }

    /// The water fades out where the floor rises to meet it: a floor 1 cm
    /// under calm water shows within a few levels of how it shows dry.
    pub(super) fn fades_at_its_shore(&mut self, case: &str) {
        let floor = self.swap_box(Vec3::new(0.0, -0.26, 40.0), Vec3::new(12.0, 0.5, 40.0));
        self.set_wind(0.0);
        let wet = self.render();
        self.set_rest_height(DRY);
        let dry = self.render();
        self.set_rest_height(0.0);
        self.restore_box(floor);
        // The floor's top, above the rows its near side takes.
        let top: Vec<usize> = (0..32 * WIDTH as usize).filter(|&index| reddish(dry[index])).collect();
        assert!(top.len() > 20, "{case}: only {} pixels of the floor", top.len());
        let difference = top
            .iter()
            .map(|&index| {
                (0..3)
                    .map(|channel| u32::from(wet[index][channel].abs_diff(dry[index][channel])))
                    .max()
                    .unwrap_or(0)
            })
            .sum::<u32>() as f32
            / top.len() as f32;
        assert!(
            difference <= 8.0,
            "{case}: the floor 1 cm under is {difference} levels off dry on average"
        );
    }

    /// Spawn a red box of `scale` m at `position` and move the sunk box out
    /// of the view.
    pub(super) fn swap_box(&mut self, position: Vec3, scale: Vec3) -> Entity {
        self.move_by(self.sunk, AWAY);
        spawn_box(&mut self.app.world, position, scale)
    }

    /// Despawn `cube` and bring the sunk box back.
    pub(super) fn restore_box(&mut self, cube: Entity) {
        assert!(self.app.world.despawn(cube));
        self.move_by(self.sunk, -AWAY);
    }

    fn move_by(&mut self, entity: Entity, offset: Vec3) {
        let mut wt = self.app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + offset,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }

    fn set_rest_height(&mut self, height: f32) {
        let mut wt = self
            .app
            .world
            .get_component_mut::<WorldTransform3D>(self.water)
            .unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam().with_y(height),
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }

    pub(super) fn set_optics(&mut self, absorption: Vec3, scattering: Vec3) {
        let mut water = self.app.world.get_component_mut::<WaterSurface>(self.water).unwrap();
        water.set_absorption(absorption.to_script()).unwrap();
        water.set_scattering(scattering.to_script()).unwrap();
    }

    pub(super) fn set_optics_default(&mut self) {
        let default = WaterSurface::default();
        self.set_optics(default.absorption().to_glam(), default.scattering().to_glam());
    }
}

pub(super) fn count(pixels: &[[u8; 4]], matches: fn([u8; 4]) -> bool) -> usize {
    pixels.iter().filter(|pixel| matches(**pixel)).count()
}

/// The mean row of the red pixels, if any.
fn red_row(pixels: &[[u8; 4]]) -> Option<f32> {
    let rows: Vec<usize> = (0..pixels.len())
        .filter(|&index| reddish(pixels[index]))
        .map(|index| index / WIDTH as usize)
        .collect();
    (!rows.is_empty()).then(|| rows.iter().sum::<usize>() as f32 / rows.len() as f32)
}
