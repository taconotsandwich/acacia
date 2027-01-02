use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_ecs::{
    Active, Resource, WorldTransform3D,
    system::param::{Query, Res, ResMut},
};
use acacia_material::SortKey;
use glam::Vec3;

use crate::line_renderer::{LineRenderer, active_camera_position};
use crate::trail_renderer::TrailRenderer;

const LINE_TRANSPARENT_SORT_LAYER: u8 = 128;

/// Material binding requested by a line draw command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMaterialBinding {
    DefaultUnlitTransparent,
}

/// Which component of an entity a draw command expands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineSource {
    Line,
    Trail,
}

/// A frame-local draw command naming the ribbon of a [`LineRenderer`] or
/// [`TrailRenderer`] the GPU expands. The points stay in the component,
/// whose ribbon revision tells the GPU copy when to follow.
#[derive(Debug, Clone, PartialEq)]
pub struct LineDrawCommand {
    pub entity: Entity,
    pub source: LineSource,
    pub material: LineMaterialBinding,
    pub sort_key: SortKey,
    pub sort_distance_sq: f32,
}

/// Frame-local transparent line draw commands.
#[derive(Debug, Clone, Default)]
pub struct LineDrawLists {
    pub transparent: Vec<LineDrawCommand>,
}

impl Resource for LineDrawLists {}

impl LineDrawLists {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.transparent.clear();
    }

    pub fn sort_back_to_front(&mut self) {
        self.transparent.sort_by(|a, b| {
            b.sort_distance_sq
                .total_cmp(&a.sort_distance_sq)
                .then_with(|| a.entity.index().cmp(&b.entity.index()))
        });
    }

    pub fn is_empty(&self) -> bool {
        self.transparent.is_empty()
    }
}

/// Collect the ribbons of lines and trails into frame-local transparent draw
/// commands, sorted back to front from the main camera.
pub fn line_renderer_collect_draws(
    lines: Query<'_, (Entity, &LineRenderer, Option<&WorldTransform3D>), Active>,
    trails: Query<'_, (Entity, &TrailRenderer), Active>,
    cameras: Query<'_, (Entity, &acacia_render3d::Camera3D, &WorldTransform3D), Active>,
    exclusive: Option<Res<'_, acacia_render3d::ExclusiveCamera3D>>,
    mut draw_lists: ResMut<'_, LineDrawLists>,
) {
    let camera_position = active_camera_position(cameras, exclusive.as_deref());
    draw_lists.clear();

    for (entity, line, transform) in lines.iter() {
        let Some(center) = line.state.ribbon.center() else {
            continue;
        };
        let sort_position = transform.map_or(center, |transform| transform.position().to_glam());
        push_ribbon_draw(
            &mut draw_lists,
            entity,
            LineSource::Line,
            sort_position,
            camera_position,
        );
    }

    for (entity, trail) in trails.iter() {
        let Some(center) = trail.state.ribbon.center() else {
            continue;
        };
        push_ribbon_draw(&mut draw_lists, entity, LineSource::Trail, center, camera_position);
    }

    draw_lists.sort_back_to_front();
}

fn push_ribbon_draw(
    draw_lists: &mut LineDrawLists,
    entity: Entity,
    source: LineSource,
    sort_position: Vec3,
    camera_position: Vec3,
) {
    draw_lists.transparent.push(LineDrawCommand {
        entity,
        source,
        material: LineMaterialBinding::DefaultUnlitTransparent,
        sort_key: SortKey::encode(LINE_TRANSPARENT_SORT_LAYER, 0, 0, entity.index()),
        sort_distance_sq: sort_position.distance_squared(camera_position),
    });
}

#[cfg(test)]
#[path = "tests/draw/mod.rs"]
mod tests;
