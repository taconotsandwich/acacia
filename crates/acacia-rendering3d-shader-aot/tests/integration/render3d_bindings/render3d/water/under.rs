//! What the eye sees from under a water surface: the water's fog over what
//! it holds, a window to the scene above, the water's blue mirrored past
//! it, and a waterline where the surface crosses the near plane.

use acacia_core::engine::ToGlam;
use acacia_ecs::WorldTransform3D;
use glam::{Quat, Vec3};

use super::scene::count;
use super::{Scene, WIDTH, bluish, reddish};

/// Where the eye looks from under the water: 5 m under the rest height,
/// 20 degrees down along +Z, as the camera above looks.
const UNDER: Vec3 = Vec3::new(0.0, -5.0, 0.0);
/// The first row that looks down as far as the camera's pitch.
const LOOKING_DOWN: usize = 27;
/// The first row that, with the camera pitched 60 degrees up, looks up
/// less than 39 degrees: past the critical angle, 41 degrees up.
const PAST_THE_WINDOW: usize = 46;

impl Scene {
    /// The checks from under the water, with the camera back above after.
    pub(super) fn looks_from_under_water(&mut self, case: &str) {
        let above = self.place_camera(UNDER);
        self.fogs_what_it_holds(case);
        self.opens_a_window_to_the_sky(case);
        self.draws_its_waterline(case);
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
        assert!(red > 20, "{case}: only {red} pixels of the box through clear water");
        // Off the box, whose edges a scaled view blends toward the black
        // around it, clear water adds no light.
        let lit = clear[down]
            .iter()
            .filter(|pixel| pixel[0] <= pixel[2] && pixel[..3].iter().any(|channel| *channel > 8))
            .count();
        assert_eq!(lit, 0, "{case}: clear water lights {lit} pixels");
    }

    /// Looking up 60 degrees from under calm water, the eye sees a box in
    /// the air through the surface, which mirrors the water's blue past the
    /// critical angle.
    fn opens_a_window_to_the_sky(&mut self, case: &str) {
        let pitch = self.turn_camera(Quat::from_rotation_x(-60f32.to_radians()));
        let aloft = self.swap_box(Vec3::new(0.0, 15.0, 16.0), Vec3::splat(10.0));
        self.set_wind(0.0);
        let mirrored = self.render();
        self.set_optics(Vec3::ZERO, Vec3::ZERO);
        let clear = self.render();
        self.set_optics_default();
        self.restore_box(aloft);
        self.turn_camera(pitch);
        let past = &mirrored[PAST_THE_WINDOW * WIDTH as usize..];
        let blue = count(past, bluish);
        assert_eq!(
            blue,
            past.len(),
            "{case}: only {blue} pixels past the window mirror the water's blue"
        );
        let red = count(&clear, reddish);
        assert!(red > 20, "{case}: only {red} pixels of the box through the window");
    }

    /// 2 cm above or under calm water and looking level, the view splits
    /// at the waterline: what looks from above the water at the sky keeps
    /// the clear, what looks from under it shows the water's blue.
    fn draws_its_waterline(&mut self, case: &str) {
        let pitch = self.turn_camera(Quat::IDENTITY);
        self.set_wind(0.0);
        // The rows clear of the waterline on either side, which crosses the
        // near plane 9 rows above or under the middle one.
        for (height, sky, water) in [(-0.02, 0..15, 22..), (0.02, 0..23, 40..)] {
            let position = self.place_camera(Vec3::new(0.0, height, 0.0));
            let pixels = self.render();
            self.place_camera(position);
            let rows =
                |range: std::ops::Range<usize>| &pixels[range.start * WIDTH as usize..range.end * WIDTH as usize];
            let lit = rows(sky)
                .iter()
                .filter(|pixel| pixel[..3].iter().any(|channel| *channel > 8))
                .count();
            assert_eq!(lit, 0, "{case}, {height} m: {lit} pixels lit above the waterline");
            let under = rows(water.start..pixels.len() / WIDTH as usize);
            let blue = count(under, bluish);
            assert_eq!(
                blue,
                under.len(),
                "{case}, {height} m: only {blue} pixels under the waterline show the water's blue"
            );
        }
        self.turn_camera(pitch);
    }

    /// Turn the camera to `rotation`, and return how it was turned.
    fn turn_camera(&mut self, rotation: Quat) -> Quat {
        let mut transform = self
            .app
            .world
            .get_component_mut::<WorldTransform3D>(self.camera)
            .unwrap();
        let previous = transform.rotation();
        *transform = acacia_ecs::engine::world_transform_3d(
            transform.position().to_glam(),
            rotation,
            transform.scale().to_glam(),
        );
        previous.to_glam()
    }

    /// Move the camera to `position`, and return where it was.
    fn place_camera(&mut self, position: Vec3) -> Vec3 {
        let mut transform = self
            .app
            .world
            .get_component_mut::<WorldTransform3D>(self.camera)
            .unwrap();
        let previous = transform.position();
        *transform = acacia_ecs::engine::world_transform_3d(
            position,
            transform.rotation().to_glam(),
            transform.scale().to_glam(),
        );
        previous.to_glam()
    }
}
