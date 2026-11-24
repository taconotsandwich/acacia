//! Early reflections by the image-source method. A source mirrored in a wall
//! sits where a reflection off that wall seems to come from, so a box room's
//! reflections up to some order are a lattice of mirrored sources.

use glam::{Quat, Vec3};

use super::RoomGraph;
use crate::spatial::paths::{VoicePath, VoiceTap};
use crate::{AudioReflectSettings, ReverbZoneBounds};

/// A room as its walls reflect sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectiveRoom {
    pub bounds: ReverbZoneBounds,
    /// Energy each bounce takes, from 0 for a perfect mirror to 1.
    pub absorption: f32,
}

/// One candidate reflection, longest paths lose to shorter ones.
pub struct Reflection {
    length: f32,
    tap: VoiceTap,
}

/// Where a room update finds reflections.
pub struct ReflectionScene<'a> {
    pub(crate) graph: &'a RoomGraph,
    pub(crate) rooms: &'a [ReflectiveRoom],
    pub(crate) settings: AudioReflectSettings,
    pub(crate) speed_of_sound: f32,
    pub(crate) sample_rate: u32,
}

impl<'a> ReflectionScene<'a> {
    pub fn new(
        graph: &'a RoomGraph,
        rooms: &'a [ReflectiveRoom],
        settings: AudioReflectSettings,
        speed_of_sound: f32,
        sample_rate: u32,
    ) -> Self {
        Self {
            graph,
            rooms,
            settings,
            speed_of_sound,
            sample_rate,
        }
    }
}

impl ReflectionScene<'_> {
    /// Add what `listener_slot` hears of sound leaving `source`, for a voice at
    /// `voice`. Walls are declared only by the room holding both ends, so a
    /// sphere, or a source in another room, reflects nothing.
    pub fn collect(
        &self,
        voice: Vec3,
        source: Vec3,
        listener_slot: usize,
        listener: Vec3,
        reflections: &mut Vec<Reflection>,
    ) {
        let Some(index) = self.graph.room_index_at(source) else {
            return;
        };
        if self.graph.room_index_at(listener) != Some(index) {
            return;
        }
        let Some(room) = self.rooms.get(index) else {
            return;
        };
        let ReverbZoneBounds::Box {
            center,
            half_extents,
            rotation,
        } = room.bounds
        else {
            return;
        };
        let level = 10f32.powf(self.settings.level_db / 20.0);
        let direct = source.distance(listener);
        let frames_per_meter = self.sample_rate as f32 / self.speed_of_sound;
        let retained = (1.0 - room.absorption).clamp(0.0, 1.0);
        images(
            (center, half_extents, rotation),
            source,
            self.settings.max_order,
            |id, image, bounces| {
                let length = image.distance(listener);
                let gain = level * retained.powf(bounces as f32 * 0.5);
                if length > self.settings.max_distance || gain <= 0.0 {
                    return;
                }
                reflections.push(Reflection {
                    length,
                    tap: VoiceTap {
                        id: listener_id(listener_slot) | id,
                        listener: listener_slot as u8,
                        path: VoicePath {
                            gain,
                            offset: image - voice,
                            ..Default::default()
                        },
                        // The direct path has no propagation delay, so a
                        // reflection arrives by how much longer its path is.
                        delay_frames: ((length - direct).max(0.0) * frames_per_meter).round()
                            as u32,
                    },
                });
            },
        );
    }

    /// The nearest reflections the settings allow, in a stable order.
    pub fn taps(&self, mut reflections: Vec<Reflection>) -> Vec<VoiceTap> {
        reflections.sort_by(|a, b| {
            a.length
                .total_cmp(&b.length)
                .then_with(|| a.tap.id.cmp(&b.tap.id))
        });
        reflections.truncate(usize::from(self.settings.max_reflections));
        reflections
            .into_iter()
            .map(|reflection| reflection.tap)
            .collect()
    }
}

const fn listener_id(slot: usize) -> u32 {
    (slot as u32) << 12
}

/// Visit every mirror image of `source` in a box, by how many walls it crossed
/// along each axis. An image crossing `n` walls along an axis sits `n` room
/// sizes away, flipped when `n` is odd. An axis with no size has no walls.
fn images(
    (center, half_extents, rotation): (Vec3, Vec3, Quat),
    source: Vec3,
    max_order: u8,
    mut visit: impl FnMut(u32, Vec3, u32),
) {
    let local = rotation.inverse() * (source - center);
    let order = i32::from(max_order);
    let axis = |walls: i32, position: f32, half: f32| {
        walls as f32 * half * 2.0 + if walls & 1 == 0 { position } else { -position }
    };
    let span = |half: f32| if half > 0.0 { order } else { 0 };
    for x in -span(half_extents.x)..=span(half_extents.x) {
        for y in -span(half_extents.y)..=span(half_extents.y) {
            for z in -span(half_extents.z)..=span(half_extents.z) {
                let bounces = x.abs() + y.abs() + z.abs();
                if bounces == 0 || bounces > order {
                    continue;
                }
                let image = Vec3::new(
                    axis(x, local.x, half_extents.x),
                    axis(y, local.y, half_extents.y),
                    axis(z, local.z, half_extents.z),
                );
                let id = ((x + order) as u32) << 8 | ((y + order) as u32) << 4 | (z + order) as u32;
                visit(id, center + rotation * image, bounces as u32);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/spatial/room_reflections.rs"]
pub(crate) mod tests;
