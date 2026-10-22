//! What the eye sees from under a water surface: the water's fog over what
//! it holds.

use acacia_ecs::GlobalTransform3D;
use glam::Vec3;

use super::scene::count;
use super::{bluish, reddish, Scene, WIDTH};

/// Where the eye looks from under the water: 5 m under the rest height,
/// 20 degrees down along +Z, as the camera above looks.
const UNDER: Vec3 = Vec3::new(0.0, -5.0, 0.0);
/// The first row that looks down as far as the camera's pitch.
const LOOKING_DOWN: usize = 27;

impl Scene {
    /// The checks from under the water, with the camera back above after.
    pub(super) fn looks_from_under_water(&mut self, case: &str) {
        let above = self.place_camera(UNDER);
        self.fogs_what_it_holds(case);
        self.place_camera(above);
    }

    /// Under calm water a box 20 m off fades into the blue of the water
    /// around it, over every row that looks down. Through water that
    /// neither absorbs nor scatters it shows over the clear.
    fn fogs_what_it_holds(&mut self, case: &str) {
        let held = self.swap_box(Vec3::new(0.0, -12.0, 20.0), Vec3::splat(4.0));
        self.set_wind(0.0);
        let fogged = self.render();
        self.set_optics(Vec3::ZERO, Vec3::ZERO);
        let clear = self.render();
        self.set_optics_default();
        self.restore_box(held);
        let down = LOOKING_DOWN * WIDTH as usize..;
        let blue = count(&fogged[down.clone()], bluish);
        assert_eq!(
            blue,
            fogged[down.clone()].len(),
            "{case}: only {blue} pixels looking down show the water's blue"
        );
        let red = count(&clear, reddish);
        assert!(
            red > 20,
            "{case}: only {red} pixels of the box through clear water"
        );
        // Off the box, whose edges a scaled view blends toward the black
        // around it, clear water adds no light.
        let lit = clear[down]
            .iter()
            .filter(|pixel| pixel[0] <= pixel[2] && pixel[..3].iter().any(|channel| *channel > 8))
            .count();
        assert_eq!(lit, 0, "{case}: clear water lights {lit} pixels");
    }

    /// Move the camera to `position`, and return where it was.
    fn place_camera(&mut self, position: Vec3) -> Vec3 {
        let transform = self
            .app
            .world
            .get_component_mut::<GlobalTransform3D>(self.camera)
            .unwrap();
        std::mem::replace(&mut transform.position, position)
    }
}
