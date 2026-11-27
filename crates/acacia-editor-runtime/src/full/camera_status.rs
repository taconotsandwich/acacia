//! The camera a session draws with, described for the Game View's status line.
//! Each linked package describes the cameras it draws with.

use std::fmt::Write;

use acacia_ecs::{IncludeInactive, World};

/// One package's cameras, described for the Game View's status line.
///
/// Linked packages answer in `order`, lowest first, and by package name where
/// two share a value; the first with an enabled camera describes it. A
/// package's value is the position its cameras had in the line before they
/// moved out of the runtime, times ten.
pub struct CameraDescriber {
    pub package: &'static str,
    pub order: u16,
    /// The camera component the line counts when no package has an enabled
    /// camera.
    pub camera: &'static str,
    /// The enabled camera the game draws its `width` by `height` frames with,
    /// by the runtime's own selection rules, described; or nothing.
    pub describe: fn(&World, u32, u32) -> Option<String>,
    /// How many of the package's cameras the world holds, inactive ones
    /// included.
    pub count: fn(&World) -> usize,
}

#[linkme::distributed_slice]
pub static CAMERA_DESCRIBERS: [CameraDescriber];

/// The camera the game draws its `width` by `height` frames with, by the
/// runtime's own selection rules.
pub(super) fn describe(world: &World, width: u32, height: u32) -> String {
    let output = format!(
        "{width}x{height} ({:.2}:1)",
        width as f32 / height.max(1) as f32
    );
    let linked = in_order(&CAMERA_DESCRIBERS);
    if let Some(camera) = linked
        .iter()
        .find_map(|describer| (describer.describe)(world, width, height))
    {
        return format!("{camera} | output {output}");
    }
    let mut status = String::from("No enabled runtime camera");
    for describer in linked {
        let _ = write!(
            status,
            " | {} {}",
            describer.camera,
            (describer.count)(world)
        );
    }
    format!("{status} | output {output}")
}

/// How many `T` cameras `world` holds, inactive ones included.
pub fn count<T: 'static>(world: &World) -> usize {
    let mut count = 0;
    world.for_each_instance::<T>(IncludeInactive, |_, _| count += 1);
    count
}

fn in_order(linked: &[CameraDescriber]) -> Vec<&CameraDescriber> {
    let mut linked: Vec<&CameraDescriber> = linked.iter().collect();
    linked.sort_by_key(|describer| (describer.order, describer.package));
    linked
}
