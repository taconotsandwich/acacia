//! Early reflections by the image-source method.
//!
//! 3D supports multi-order reflections off finite `Box` zones.
//! 2D supports `Rect` mirror lattice reflections and first-order `Polygon` edge reflections.
//! Round shapes (`Circle`, `Sphere`, `Capsule`, `Cylinder`) and 3D `ConvexHull` produce none.

#[cfg(feature = "dimension-2d")]
use glam::{Mat2, Vec2};
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

use super::{RoomGraph, RoomSpace};
use crate::AudioReflectSettings;
use crate::spatial::paths::{VoicePath, VoiceTap};

/// A room as its walls reflect sound.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectiveRoom<S: RoomSpace> {
    pub geometry: S::Geometry,
    /// Energy each bounce takes, from 0 for a perfect mirror to 1.
    pub absorption: f32,
}

#[cfg(feature = "dimension-2d")]
pub type ReflectiveRoom2D = ReflectiveRoom<super::Space2D>;
#[cfg(feature = "dimension-3d")]
pub type ReflectiveRoom3D = ReflectiveRoom<super::Space3D>;

/// One candidate reflection, longest paths lose to shorter ones.
pub struct Reflection {
    length: f32,
    tap: VoiceTap,
}

/// Dimension-specific reflection wall generation over a room's prepared geometry.
pub trait ReflectionSpace: RoomSpace {
    fn collect_images(
        geometry: &Self::Geometry,
        source: Self::Point,
        listener: Self::Point,
        max_order: u8,
        visit: impl FnMut(u32, Self::Point, u32),
    );
}

#[cfg(feature = "dimension-2d")]
impl ReflectionSpace for super::Space2D {
    fn collect_images(
        geometry: &Self::Geometry,
        source: Vec2,
        listener: Vec2,
        max_order: u8,
        mut visit: impl FnMut(u32, Vec2, u32),
    ) {
        if let Some((center, half_extents, angle)) = geometry.rect_placement() {
            images_2d((center, half_extents, angle), source, max_order, visit);
        } else {
            polygon_first_order(geometry, source, listener, &mut visit);
        }
    }
}

#[cfg(feature = "dimension-3d")]
impl ReflectionSpace for super::Space3D {
    fn collect_images(
        geometry: &Self::Geometry,
        source: Vec3,
        _listener: Vec3,
        max_order: u8,
        visit: impl FnMut(u32, Vec3, u32),
    ) {
        if let Some((center, half_extents, rotation)) = geometry.box_placement() {
            images_3d((center, half_extents, rotation), source, max_order, visit);
        }
    }
}

/// Where a room update finds reflections in one spatial dimension.
pub struct ReflectionScene<'a, S: RoomSpace> {
    pub graph: &'a RoomGraph<S>,
    pub rooms: &'a [ReflectiveRoom<S>],
    pub settings: AudioReflectSettings,
    pub speed_of_sound: f32,
    pub sample_rate: u32,
}

impl<'a, S: RoomSpace> ReflectionScene<'a, S> {
    pub fn new(
        graph: &'a RoomGraph<S>,
        rooms: &'a [ReflectiveRoom<S>],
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

impl<S: ReflectionSpace> ReflectionScene<'_, S> {
    /// Add what `listener_slot` hears of sound leaving `source`, for a voice at `voice`.
    pub fn collect(
        &self,
        voice: S::Point,
        source: S::Point,
        listener_slot: usize,
        listener: S::Point,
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
        let level = 10f32.powf(self.settings.level_db / 20.0);
        let direct = S::distance(source, listener);
        let frames_per_meter = self.sample_rate as f32 / self.speed_of_sound;
        let retained = (1.0 - room.absorption).clamp(0.0, 1.0);
        S::collect_images(
            &room.geometry,
            source,
            listener,
            self.settings.max_order,
            |id, image, bounces| {
                let length = S::distance(image, listener);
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
                            offset: S::lift_offset(S::sub(image, voice)),
                            ..Default::default()
                        },
                        delay_frames: ((length - direct).max(0.0) * frames_per_meter).round() as u32,
                    },
                });
            },
        );
    }

    /// The nearest reflections the settings allow, in a stable order.
    pub fn taps(&self, mut reflections: Vec<Reflection>) -> Vec<VoiceTap> {
        reflections.sort_by(|a, b| a.length.total_cmp(&b.length).then_with(|| a.tap.id.cmp(&b.tap.id)));
        reflections.truncate(usize::from(self.settings.max_reflections));
        reflections.into_iter().map(|reflection| reflection.tap).collect()
    }
}

const fn listener_id(slot: usize) -> u32 {
    (slot as u32) << 12
}

#[cfg(feature = "dimension-2d")]
fn images_2d(
    (center, half_extents, angle): (Vec2, Vec2, f32),
    source: Vec2,
    max_order: u8,
    mut visit: impl FnMut(u32, Vec2, u32),
) {
    let rot = Mat2::from_angle(angle);
    let local = rot.transpose() * (source - center);
    let order = i32::from(max_order);
    let axis = |walls: i32, position: f32, half: f32| {
        walls as f32 * half * 2.0 + if walls & 1 == 0 { position } else { -position }
    };
    let span = |half: f32| if half > 0.0 { order } else { 0 };
    for x in -span(half_extents.x)..=span(half_extents.x) {
        for y in -span(half_extents.y)..=span(half_extents.y) {
            let bounces = x.abs() + y.abs();
            if bounces == 0 || bounces > order {
                continue;
            }
            let image = Vec2::new(axis(x, local.x, half_extents.x), axis(y, local.y, half_extents.y));
            let id = ((x + order) as u32) << 8 | ((y + order) as u32) << 4;
            visit(id, center + rot * image, bounces as u32);
        }
    }
}

#[cfg(feature = "dimension-2d")]
fn polygon_first_order(
    geometry: &acacia_zone::ZoneGeometry2D,
    source: Vec2,
    listener: Vec2,
    visit: &mut impl FnMut(u32, Vec2, u32),
) {
    let mut edge_index = 0u32;
    geometry.for_each_polygon_edge(|a, b| {
        let idx = edge_index;
        edge_index = edge_index.saturating_add(1);
        let edge = b - a;
        let len_sq = edge.length_squared();
        if !len_sq.is_finite() || len_sq <= 1e-10 {
            return;
        }
        let n = Vec2::new(-edge.y, edge.x) / len_sq.sqrt();
        let d_src = (source - a).dot(n);
        let d_lst = (listener - a).dot(n);
        if d_src * d_lst <= 0.0 {
            return;
        }
        let image = source - 2.0 * d_src * n;
        let d_img = -d_src;
        let denom = d_img.abs() + d_lst.abs();
        if denom <= 1e-10 {
            return;
        }
        let hit = image.lerp(listener, d_img.abs() / denom);
        let seg_t = (hit - a).dot(edge) / len_sq;
        if !(0.0..=1.0).contains(&seg_t) {
            return;
        }
        let leg1 = hit - source;
        let d1 = leg1.length();
        if d1 > 1e-4 {
            let max_toi = d1 * (1.0 - 1e-3);
            if geometry.ray_toi(source, leg1 / d1, max_toi, false).is_some() {
                return;
            }
        }
        let leg2 = hit - listener;
        let d2 = leg2.length();
        if d2 > 1e-4 {
            let max_toi = d2 * (1.0 - 1e-3);
            if geometry.ray_toi(listener, leg2 / d2, max_toi, false).is_some() {
                return;
            }
        }
        visit(0x0800 | (idx & 0x07FF), image, 1);
    });
}

#[cfg(feature = "dimension-3d")]
fn images_3d(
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

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../tests/spatial/room_reflections.rs"]
pub(crate) mod tests;
