//! The World View extension that draws the open tween's motion paths: for
//! each position track the path its node follows, the keys on it, the
//! playhead and, on the selected key, a move handle.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor::theme::viewport::{
    GIZMO_2D_LENGTH_PX, GIZMO_3D_LENGTH_PX, GIZMO_ACTIVE_HOVER_WIDTH_DELTA_PX, GIZMO_LINE_WIDTH_PX,
    TWEEN_KEY_RING_SIZE_PX, TWEEN_KEY_RING_WIDTH_PX, TWEEN_KEY_SIZE_PX, TWEEN_PATH_WIDTH_PX, TWEEN_PLAYHEAD_SIZE_PX,
    rgba_u8,
};
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGesture, WorldViewGuidePainter,
    WorldViewPointer, WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewSurface,
};
use acacia_tween::TweenBindings;
use acacia_tween::target::TransformProperty;
use glam::{Vec2, Vec3};

use super::gesture::MotionGesture;
use super::sampling::{Dimension, Frame, PositionProbe, sample_paths};
use super::view::{MotionKey, TweenMotionView};
use crate::tween_preview::bindings::resolve_bindings;
use crate::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};

/// How far, in logical pixels, a pointer may be from a move handle's axis
/// to take it.
const HANDLE_GRAB_PX: f32 = 6.0;
/// The size of the disc that tips each axis of the move handle.
const HANDLE_TIP_PX: f32 = 8.0;

/// One position track's path: the world positions the clip moves its node
/// through, evenly spaced in time.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionPath {
    pub binding: String,
    pub points: Vec<Vec3>,
}

/// A key placed in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedKey {
    pub key: MotionKey,
    pub dimension: Dimension,
    pub frame: Frame,
    pub world: Vec3,
}

/// What the view draws for the tween: sampled once per tween, bindings and
/// world.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sampled {
    duration: f64,
    paths: Vec<MotionPath>,
    keys: Vec<PlacedKey>,
}

#[derive(Clone, Debug, PartialEq)]
struct Source {
    view: TweenMotionView,
    entities: Vec<(String, Entity)>,
}

/// The Timeline's selection and playhead, as the snapshot published them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Selection {
    track: String,
    clip: String,
    playhead: f64,
}

struct Drag {
    key: usize,
    axis: Vec3,
    /// Pixels the pointer travels for one world unit along `axis`.
    pixels_per_unit: Vec2,
    pointer: Vec2,
    start: Vec3,
    to: Vec3,
}

#[derive(Default)]
pub(crate) struct TweenMotionPaths {
    source: Option<Source>,
    sampled: Sampled,
    selection: Selection,
    drag: Option<Drag>,
    /// A press this extension took: its drag and release are its own.
    holding: bool,
}

impl TweenMotionPaths {
    fn sample(&mut self, world: &mut World, entity_to_node: &HashMap<Entity, String>, view: &TweenMotionView) {
        let nodes: HashMap<&str, Entity> = entity_to_node
            .iter()
            .map(|(entity, node)| (node.as_str(), *entity))
            .collect();
        let entities = view
            .bindings
            .iter()
            .filter_map(|binding| Some((binding.name.clone(), *nodes.get(binding.node_id.as_str())?)))
            .collect();
        let source = Source {
            view: view.clone(),
            entities,
        };
        if self.source.as_ref() == Some(&source) {
            return;
        }
        self.sampled = sample_view(world, entity_to_node, &source.view).unwrap_or_default();
        if self.drag.as_ref().is_some_and(|_| {
            self.source
                .as_ref()
                .is_none_or(|old| old.view.revision != source.view.revision)
        }) {
            self.drag = None;
        }
        self.source = Some(source);
    }

    fn selected_key(&self) -> Option<usize> {
        (!self.selection.clip.is_empty())
            .then(|| {
                self.sampled.keys.iter().position(|placed| {
                    placed.key.track == self.selection.track && placed.key.clip == self.selection.clip
                })
            })
            .flatten()
    }

    fn path_selected(&self, binding: &str) -> bool {
        self.sampled
            .keys
            .iter()
            .any(|placed| placed.key.binding == binding && placed.key.track == self.selection.track)
    }

    /// Where the key draws: dragged, or placed.
    fn key_world(&self, index: usize) -> Vec3 {
        match &self.drag {
            Some(drag) if drag.key == index => drag.to,
            _ => self.sampled.keys[index].world,
        }
    }

    /// Where `path` stands at the Timeline playhead, between the two
    /// samples around it.
    fn playhead(&self, path: &MotionPath) -> Option<Vec3> {
        let last = path.points.len().checked_sub(1)?;
        if self.sampled.duration <= 0.0 || last == 0 {
            return path.points.first().copied();
        }
        let at = (self.selection.playhead / self.sampled.duration).clamp(0.0, 1.0) * last as f64;
        let index = (at.floor() as usize).min(last);
        let next = (index + 1).min(last);
        Some(path.points[index].lerp(path.points[next], (at - index as f64) as f32))
    }
}

/// The key's axes as the move handle draws them.
struct HandleAxis {
    axis: Vec3,
    color: [u8; 4],
    origin: Vec2,
    tip: Vec2,
    pixels_per_unit: Vec2,
}

fn handle_axes(context: &WorldViewContext<'_>, placed: &PlacedKey, at: Vec3) -> Vec<HandleAxis> {
    let scale = context.info.scale_factor as f32;
    let Some(origin) = context.projection.screen_point(at) else {
        return Vec::new();
    };
    let origin = Vec2::from_array(origin);
    let length = match context.projection.rect_2d() {
        Some(_) => GIZMO_2D_LENGTH_PX,
        None => GIZMO_3D_LENGTH_PX,
    } * scale;
    let colors = context.info.palette.axes();
    [Vec3::X, Vec3::Y, Vec3::Z]
        .into_iter()
        .zip(colors)
        .take(placed.dimension.components())
        .filter_map(|(axis, color)| {
            let unit = Vec2::from_array(context.projection.screen_point(at + axis)?) - origin;
            (unit.length() > 1.0).then(|| HandleAxis {
                axis,
                color: rgba_u8(color),
                origin,
                tip: origin + unit.normalize() * length,
                pixels_per_unit: unit,
            })
        })
        .collect()
}

fn distance_to_segment(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let span = to - from;
    let along = ((point - from).dot(span) / span.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
    point.distance(from + span * along)
}

impl WorldViewExtension for TweenMotionPaths {
    fn sync_snapshot(
        &mut self,
        world: &mut World,
        entity_to_node: &HashMap<Entity, String>,
        snapshot: &EditorPanelSnapshot,
    ) {
        match snapshot.extensions.get::<TweenMotionView>() {
            Some(view) => self.sample(world, entity_to_node, view),
            None => {
                *self = Self::default();
                return;
            }
        }
        let selection = &snapshot.timeline_selection;
        self.selection = Selection {
            track: selection.track.clone(),
            clip: selection.clip.clone(),
            playhead: f64::from(selection.playhead),
        };
    }

    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor || self.sampled.paths.is_empty() {
            return;
        }
        let scale = context.info.scale_factor as f32;
        let palette = context.info.palette;
        let screen = |world: Vec3| context.projection.screen_point(world);
        for path in &self.sampled.paths {
            let color = rgba_u8(palette.guide(self.path_selected(&path.binding)));
            let mut previous = None;
            for point in &path.points {
                let current = screen(*point);
                if let (Some(from), Some(to)) = (previous.flatten(), current) {
                    painter.screen_line(from, to, TWEEN_PATH_WIDTH_PX * scale, color);
                }
                previous = Some(current);
            }
        }
        let selected = self.selected_key();
        for index in 0..self.sampled.keys.len() {
            let Some(center) = screen(self.key_world(index)) else {
                continue;
            };
            if selected == Some(index) {
                let accent = rgba_u8(palette.accent);
                painter.screen_disc(center, TWEEN_KEY_SIZE_PX * scale, accent);
                painter.screen_ring(
                    center,
                    TWEEN_KEY_RING_SIZE_PX * scale,
                    TWEEN_KEY_RING_WIDTH_PX * scale,
                    accent,
                );
            } else {
                painter.screen_disc(center, TWEEN_KEY_SIZE_PX * scale, rgba_u8(palette.text));
            }
        }
        for path in &self.sampled.paths {
            if let Some(center) = self.playhead(path).and_then(screen) {
                painter.screen_disc(center, TWEEN_PLAYHEAD_SIZE_PX * scale, rgba_u8(palette.accent));
            }
        }
        if let Some(index) = selected {
            let placed = &self.sampled.keys[index];
            let dragged = self.drag.as_ref().map(|drag| drag.axis);
            for axis in handle_axes(context, placed, self.key_world(index)) {
                // The dragged axis is the gizmo's active part: `--text`, and
                // wider, as the transform gizmo draws it.
                let (color, width) = if dragged == Some(axis.axis) {
                    (
                        rgba_u8(palette.text),
                        GIZMO_LINE_WIDTH_PX + GIZMO_ACTIVE_HOVER_WIDTH_DELTA_PX,
                    )
                } else {
                    (axis.color, GIZMO_LINE_WIDTH_PX)
                };
                painter.screen_line(axis.origin.to_array(), axis.tip.to_array(), width * scale, color);
                painter.screen_disc(axis.tip.to_array(), HANDLE_TIP_PX * scale, color);
            }
        }
    }

    fn pointer(&mut self, context: &WorldViewContext<'_>, pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        let position = Vec2::from_array(pointer.position);
        match pointer.phase {
            WorldViewPointerPhase::Press => self.press(context, position),
            WorldViewPointerPhase::Drag => {
                if let Some(drag) = self.drag.as_mut() {
                    let travelled =
                        (position - drag.pointer).dot(drag.pixels_per_unit) / drag.pixels_per_unit.length_squared();
                    drag.to = drag.start + drag.axis * travelled;
                }
                self.hold()
            }
            WorldViewPointerPhase::Release => self.release(),
            WorldViewPointerPhase::Cancel => {
                self.drag = None;
                self.holding = false;
                WorldViewPointerOutcome::Ignored
            }
        }
    }
}

impl TweenMotionPaths {
    fn hold(&self) -> WorldViewPointerOutcome {
        if self.holding {
            WorldViewPointerOutcome::Captured
        } else {
            WorldViewPointerOutcome::Ignored
        }
    }

    fn press(&mut self, context: &WorldViewContext<'_>, position: Vec2) -> WorldViewPointerOutcome {
        let Some(source) = self.source.as_ref().filter(|_| !self.sampled.keys.is_empty()) else {
            return WorldViewPointerOutcome::Ignored;
        };
        let revision = source.view.revision.clone();
        let scale = context.info.scale_factor as f32;
        if let Some(index) = self.selected_key() {
            let placed = &self.sampled.keys[index];
            let at = self.key_world(index);
            let hit = handle_axes(context, placed, at).into_iter().find(|axis| {
                distance_to_segment(position, axis.origin, axis.tip) <= HANDLE_GRAB_PX * scale
                    || position.distance(axis.tip) <= HANDLE_TIP_PX * scale * 0.5
            });
            if let Some(axis) = hit {
                self.drag = Some(Drag {
                    key: index,
                    axis: axis.axis,
                    pixels_per_unit: axis.pixels_per_unit,
                    pointer: position,
                    start: at,
                    to: at,
                });
                self.holding = true;
                return WorldViewPointerOutcome::Captured;
            }
        }
        let radius = TWEEN_KEY_RING_SIZE_PX * scale * 0.5;
        let hit = self
            .sampled
            .keys
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                let center = Vec2::from_array(context.projection.screen_point(self.key_world(index))?);
                Some((index, center.distance(position)))
            })
            .filter(|(_, distance)| *distance <= radius)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((index, _)) = hit else {
            return WorldViewPointerOutcome::Ignored;
        };
        let key = &self.sampled.keys[index].key;
        self.holding = true;
        WorldViewPointerOutcome::Gesture(WorldViewGesture {
            package: super::PACKAGE,
            payload: MotionGesture::SelectKey {
                revision,
                track: key.track.clone(),
                clip: key.clip.clone(),
            }
            .to_json(),
        })
    }

    fn release(&mut self) -> WorldViewPointerOutcome {
        let holding = std::mem::take(&mut self.holding);
        let Some(drag) = self.drag.take() else {
            return if holding {
                WorldViewPointerOutcome::Captured
            } else {
                WorldViewPointerOutcome::Ignored
            };
        };
        let (Some(source), Some(placed)) = (self.source.as_ref(), self.sampled.keys.get(drag.key)) else {
            return WorldViewPointerOutcome::Captured;
        };
        if drag.to == drag.start {
            return WorldViewPointerOutcome::Captured;
        }
        let Some(local) = placed.frame.to_local(drag.to) else {
            return WorldViewPointerOutcome::Captured;
        };
        let value = local.to_array()[..placed.dimension.components()].to_vec();
        WorldViewPointerOutcome::Gesture(WorldViewGesture {
            package: super::PACKAGE,
            payload: MotionGesture::MoveKey {
                revision: source.view.revision.clone(),
                asset_id: source.view.asset_id.clone(),
                node: placed.key.node,
                value,
            }
            .to_json(),
        })
    }
}

/// The position track a binding makes: its node's dimension, and whether the
/// target is local.
fn position_track(binding: &TweenPreviewBinding) -> Option<(Dimension, bool)> {
    use TransformProperty::*;
    match binding.target {
        TweenPreviewTarget::Transform(LocalPosition2D) => Some((Dimension::D2, true)),
        TweenPreviewTarget::Transform(LocalPosition3D) => Some((Dimension::D3, true)),
        TweenPreviewTarget::Transform(WorldPosition2D) => Some((Dimension::D2, false)),
        TweenPreviewTarget::Transform(WorldPosition3D) => Some((Dimension::D3, false)),
        _ => None,
    }
}

/// Sample `view`'s clip in `world`: the path of each position target and a
/// key per vector clip. `None` when the clip cannot play there: a target
/// unbound, or a clip that never ends.
fn sample_view(world: &mut World, entity_to_node: &HashMap<Entity, String>, view: &TweenMotionView) -> Option<Sampled> {
    let clip = view.clip()?;
    let duration = clip.duration();
    if !duration.is_finite() {
        return None;
    }
    let nodes: HashMap<&str, Entity> = entity_to_node
        .iter()
        .map(|(entity, node)| (node.as_str(), *entity))
        .collect();
    let bindings: TweenBindings = resolve_bindings(world, &view.bindings, |node| nodes.get(node).copied()).ok()?;
    let tracks: Vec<(&TweenPreviewBinding, PositionProbe)> = view
        .bindings
        .iter()
        .filter_map(|binding| {
            let (dimension, local) = position_track(binding)?;
            let entity = *nodes.get(binding.node_id.as_str())?;
            Some((
                binding,
                PositionProbe {
                    entity,
                    dimension,
                    local,
                },
            ))
        })
        .collect();
    let probes: Vec<PositionProbe> = tracks.iter().map(|(_, probe)| *probe).collect();
    let points = sample_paths(world, &clip, &bindings, &probes, duration).ok()?;
    let paths = tracks
        .iter()
        .zip(points)
        .map(|((binding, _), points)| MotionPath {
            binding: binding.name.clone(),
            points,
        })
        .collect();
    let keys = view
        .keys
        .iter()
        .filter_map(|key| {
            let (_, probe) = tracks.iter().find(|(binding, _)| binding.name == key.binding)?;
            let local = match key.value[..] {
                [x, y] if probe.dimension == Dimension::D2 => Vec3::new(x, y, 0.0),
                [x, y, z] if probe.dimension == Dimension::D3 => Vec3::new(x, y, z),
                _ => return None,
            };
            let frame = Frame::of(world, *probe);
            Some(PlacedKey {
                key: key.clone(),
                dimension: probe.dimension,
                frame,
                world: frame.to_world(local),
            })
        })
        .collect();
    Some(Sampled { duration, paths, keys })
}

const MOTION_PATHS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: super::PACKAGE,
    order: 40,
    create: || Box::<TweenMotionPaths>::default(),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(MOTION_PATHS);
}

#[cfg(test)]
#[path = "../tests/motion_paths/world_view.rs"]
mod tests;
