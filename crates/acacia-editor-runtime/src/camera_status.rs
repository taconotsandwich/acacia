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

/// The camera the game draws its `width` by `height` frames with, by the
/// runtime's own selection rules.
pub(super) fn describe(world: &World, width: u32, height: u32) -> String {
    let output = format!("{width}x{height} ({:.2}:1)", width as f32 / height.max(1) as f32);
    let linked = in_order(acacia_editor_protocol::editor_registry().entries::<CameraDescriber>());
    if let Some(camera) = linked
        .iter()
        .find_map(|describer| (describer.describe)(world, width, height))
    {
        return format!("{camera} | output {output}");
    }
    let mut status = String::from("No enabled runtime camera");
    for describer in linked {
        let _ = write!(status, " | {} {}", describer.camera, (describer.count)(world));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_describe(_world: &World, _width: u32, _height: u32) -> Option<String> {
        None
    }

    fn stub_count(_world: &World) -> usize {
        0
    }

    #[test]
    fn in_order_sorts_describers_by_order_then_package() {
        let linked = [
            CameraDescriber {
                package: "z-pkg",
                order: 20,
                camera: "CamZ",
                describe: stub_describe,
                count: stub_count,
            },
            CameraDescriber {
                package: "b-pkg",
                order: 10,
                camera: "CamB",
                describe: stub_describe,
                count: stub_count,
            },
            CameraDescriber {
                package: "a-pkg",
                order: 10,
                camera: "CamA",
                describe: stub_describe,
                count: stub_count,
            },
        ];

        let ordered: Vec<&str> = in_order(&linked).into_iter().map(|entry| entry.package).collect();
        assert_eq!(ordered, vec!["a-pkg", "b-pkg", "z-pkg"]);
    }
}
