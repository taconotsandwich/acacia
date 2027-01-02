use acacia_app::Time;
use acacia_core::engine::ToGlam;
use acacia_core::{Color, Entity, OverflowPolicy, RingBuffer};
use acacia_ecs::{
    Active, Commands, Component, Deactivated, IncludeInactive, WorldTransform3D,
    system::param::{Query, Res},
};
use acacia_node::NodeComponent;
use glam::Vec3;
use std::num::NonZeroUsize;

use crate::engine::{self, TrailRendererState};
use crate::ribbon::RibbonShape;
use crate::types::{LineAlignment, LineRendererError, TextureMode};

const MAX_TRAIL_SAMPLES_PER_UPDATE: usize = 4096;

/// A single recorded trail point with position and timestamp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailPoint {
    pub position: Vec3,
    /// Engine time (seconds) when this point was recorded.
    pub timestamp: f32,
}

/// The fewest points a trail buffer holds before it grows.
const MIN_TRAIL_CAPACITY: NonZeroUsize = NonZeroUsize::new(4).unwrap();

/// Ring buffer for trail points, oldest first, that doubles its capacity
/// when a point finds it full.
#[derive(Debug, Clone)]
pub struct TrailRingBuffer {
    points: RingBuffer<TrailPoint>,
}

impl TrailRingBuffer {
    /// Create a new ring buffer with the given capacity, at least four points.
    pub fn new(capacity: usize) -> Self {
        let capacity =
            NonZeroUsize::new(capacity).map_or(MIN_TRAIL_CAPACITY, |capacity| capacity.max(MIN_TRAIL_CAPACITY));
        Self {
            points: RingBuffer::new(capacity, OverflowPolicy::Error),
        }
    }

    /// Number of active points in the buffer.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Capacity of the buffer.
    pub fn capacity(&self) -> usize {
        self.points.capacity()
    }

    /// Record a new point if distance from the last point is >= min_vertex_distance.
    /// Returns true if a point was actually added.
    pub fn record(&mut self, position: Vec3, timestamp: f32, min_vertex_distance: f32) -> bool {
        if let Some(last) = self.points.back()
            && last.position.distance(position) < min_vertex_distance
        {
            return false;
        }

        if self.points.is_full() {
            self.grow();
        }
        // The buffer has room once it has grown, so the push lands.
        let _ = self.points.push(TrailPoint { position, timestamp });
        true
    }

    /// Double the capacity, keeping the points oldest to newest.
    fn grow(&mut self) {
        let doubled = NonZeroUsize::new(self.points.capacity().saturating_mul(2)).unwrap_or(MIN_TRAIL_CAPACITY);
        let mut grown = RingBuffer::new(doubled, OverflowPolicy::Error);
        while let Some(point) = self.points.pop() {
            // The grown buffer holds twice the points of this one.
            let _ = grown.push(point);
        }
        self.points = grown;
    }

    /// Evict points older than `lifetime` seconds relative to `current_time`.
    /// Returns the interpolated position/fraction of the partially-expired oldest
    /// point, if any.
    pub fn evict(&mut self, current_time: f32, lifetime: f32) -> Option<(Vec3, f32)> {
        let deadline = current_time - lifetime;
        let mut partial = None;

        while let Some(&point) = self.points.front() {
            if point.timestamp >= deadline {
                // This point is still alive. Check for partial fade.
                break;
            }

            // This point is fully expired. Check if there's a next point for
            // partial interpolation before removing.
            if self.points.len() > 1 {
                let next = self.points[1];
                if next.timestamp >= deadline {
                    // The oldest point expired but the next hasn't. Compute
                    // the fractional position.
                    let span = next.timestamp - point.timestamp;
                    if span > 0.0 {
                        let t = (deadline - point.timestamp) / span;
                        let interp_pos = point.position.lerp(next.position, t);
                        let remaining_frac = 1.0 - t;
                        partial = Some((interp_pos, remaining_frac));
                    }
                }
            }

            // Remove the oldest point
            self.points.pop();
        }

        partial
    }

    /// Iterate over active points from oldest to newest.
    pub fn active_points(&self) -> TrailPointIter<'_> {
        TrailPointIter {
            points: &self.points,
            next: 0,
        }
    }

    /// Remove all points.
    pub fn clear(&mut self) {
        self.points.clear();
    }
}

impl Default for TrailRingBuffer {
    fn default() -> Self {
        Self::new(128)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TrailSamplingState {
    last_sample: Option<TrailPoint>,
    distance_since_recorded: f32,
}

impl TrailSamplingState {
    fn reset(&mut self) {
        self.last_sample = None;
        self.distance_since_recorded = 0.0;
    }
}

/// Iterator over active trail points (oldest to newest).
pub struct TrailPointIter<'a> {
    points: &'a RingBuffer<TrailPoint>,
    next: usize,
}

impl<'a> Iterator for TrailPointIter<'a> {
    type Item = &'a TrailPoint;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == self.points.len() {
            return None;
        }
        let point = &self.points[self.next];
        self.next += 1;
        Some(point)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.points.len() - self.next;
        (remaining, Some(remaining))
    }
}

impl<'a> ExactSizeIterator for TrailPointIter<'a> {}

/// Trail renderer component. Automatically records trail points as the entity
/// moves and renders a fading ribbon behind it.
#[derive(Debug, Clone, NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.TrailRenderer",
    icon = acacia_node::EditorIcons::SPARKLES,
    category = Rendering,
    dimension = Requires3D
)]
#[component(name = "TrailRenderer", enableable)]
pub struct TrailRenderer {
    /// Duration in seconds that each trail point persists.
    #[node_component(rename = "Time", default = 5.0)]
    pub(crate) time: f32,
    /// Minimum world-space distance before a new point is recorded.
    #[node_component(rename = "MinVertexDistance", default = 0.1)]
    pub(crate) min_vertex_distance: f32,
    /// Width at the newest end of the trail.
    #[node_component(rename = "StartWidth", default = 1.0)]
    pub(crate) start_width: f32,
    /// Width at the oldest (fading) end of the trail.
    #[node_component(rename = "EndWidth", default = 1.0)]
    pub(crate) end_width: f32,
    /// Color at the newest end, in sRGB.
    #[node_component(rename = "StartColor")]
    pub(crate) start_color: Color,
    /// Color at the oldest end, in sRGB.
    #[node_component(rename = "EndColor")]
    pub(crate) end_color: Color,
    /// Number of smoothing subdivisions at corners.
    #[node_component(rename = "CornerVertices")]
    pub(crate) corner_vertices: u32,
    /// Number of rounded end-cap subdivisions.
    #[node_component(rename = "EndCapVertices")]
    pub(crate) end_cap_vertices: u32,
    /// How the trail ribbon is oriented.
    #[node_component(rename = "Alignment")]
    pub(crate) alignment: LineAlignment,
    /// How UV.x is generated along the trail.
    #[node_component(rename = "TextureMode")]
    pub(crate) texture_mode: TextureMode,
    /// If true, destroy the entity when the trail fully fades and emission stops.
    #[node_component(rename = "Autodestruct")]
    pub(crate) autodestruct: bool,
    /// Whether new points are being recorded.
    #[node_component(rename = "Emitting", default = true)]
    pub(crate) emitting: bool,
    #[node_component(skip)]
    pub(crate) state: TrailRendererState,
}

impl Default for TrailRenderer {
    fn default() -> Self {
        Self {
            time: 5.0,
            min_vertex_distance: 0.1,
            start_width: 1.0,
            end_width: 1.0,
            start_color: Color::WHITE,
            end_color: Color::WHITE,
            corner_vertices: 0,
            end_cap_vertices: 0,
            alignment: LineAlignment::View,
            texture_mode: TextureMode::Stretch,
            autodestruct: false,
            emitting: true,
            state: TrailRendererState::default(),
        }
    }
}

impl TrailRenderer {
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Errors, and changes nothing, unless the time is finite and not negative.
    pub fn set_time(&mut self, time: f32) -> Result<(), LineRendererError> {
        let time = engine::check_trail_set_time(self, time)?;
        self.store_time(time);
        Ok(())
    }

    pub(crate) fn store_time(&mut self, time: f32) {
        self.time = time;
    }

    pub fn with_time(mut self, time: f32) -> Result<Self, LineRendererError> {
        self.set_time(time)?;
        Ok(self)
    }

    pub fn min_vertex_distance(&self) -> f32 {
        self.min_vertex_distance
    }

    /// Errors, and changes nothing, unless the distance is finite and not negative.
    pub fn set_min_vertex_distance(&mut self, distance: f32) -> Result<(), LineRendererError> {
        let distance = engine::check_trail_set_min_vertex_distance(self, distance)?;
        self.store_min_vertex_distance(distance);
        Ok(())
    }

    pub(crate) fn store_min_vertex_distance(&mut self, distance: f32) {
        self.min_vertex_distance = distance;
    }

    pub fn with_min_vertex_distance(mut self, distance: f32) -> Result<Self, LineRendererError> {
        self.set_min_vertex_distance(distance)?;
        Ok(self)
    }

    pub fn start_width(&self) -> f32 {
        self.start_width
    }

    /// Errors, and changes nothing, unless the width is finite and not negative.
    pub fn set_start_width(&mut self, width: f32) -> Result<(), LineRendererError> {
        let width = engine::check_trail_set_start_width(self, width)?;
        self.store_start_width(width);
        Ok(())
    }

    pub(crate) fn store_start_width(&mut self, width: f32) {
        self.start_width = width;
    }

    pub fn with_start_width(mut self, width: f32) -> Result<Self, LineRendererError> {
        self.set_start_width(width)?;
        Ok(self)
    }

    pub fn end_width(&self) -> f32 {
        self.end_width
    }

    /// Errors, and changes nothing, unless the width is finite and not negative.
    pub fn set_end_width(&mut self, width: f32) -> Result<(), LineRendererError> {
        let width = engine::check_trail_set_end_width(self, width)?;
        self.store_end_width(width);
        Ok(())
    }

    pub(crate) fn store_end_width(&mut self, width: f32) {
        self.end_width = width;
    }

    pub fn with_end_width(mut self, width: f32) -> Result<Self, LineRendererError> {
        self.set_end_width(width)?;
        Ok(self)
    }

    pub fn start_color(&self) -> Color {
        self.start_color
    }

    pub fn set_start_color(&mut self, color: Color) {
        self.start_color = color;
    }

    #[must_use]
    pub fn with_start_color(mut self, color: Color) -> Self {
        self.start_color = color;
        self
    }

    pub fn end_color(&self) -> Color {
        self.end_color
    }

    pub fn set_end_color(&mut self, color: Color) {
        self.end_color = color;
    }

    #[must_use]
    pub fn with_end_color(mut self, color: Color) -> Self {
        self.end_color = color;
        self
    }

    pub fn corner_vertices(&self) -> u32 {
        self.corner_vertices
    }

    pub fn set_corner_vertices(&mut self, count: u32) {
        self.corner_vertices = count;
    }

    #[must_use]
    pub fn with_corner_vertices(mut self, count: u32) -> Self {
        self.corner_vertices = count;
        self
    }

    pub fn end_cap_vertices(&self) -> u32 {
        self.end_cap_vertices
    }

    pub fn set_end_cap_vertices(&mut self, count: u32) {
        self.end_cap_vertices = count;
    }

    #[must_use]
    pub fn with_end_cap_vertices(mut self, count: u32) -> Self {
        self.end_cap_vertices = count;
        self
    }

    pub fn alignment(&self) -> LineAlignment {
        self.alignment
    }

    pub fn set_alignment(&mut self, alignment: LineAlignment) {
        self.alignment = alignment;
    }

    #[must_use]
    pub fn with_alignment(mut self, alignment: LineAlignment) -> Self {
        self.alignment = alignment;
        self
    }

    pub fn texture_mode(&self) -> TextureMode {
        self.texture_mode
    }

    pub fn set_texture_mode(&mut self, texture_mode: TextureMode) {
        self.texture_mode = texture_mode;
    }

    #[must_use]
    pub fn with_texture_mode(mut self, texture_mode: TextureMode) -> Self {
        self.texture_mode = texture_mode;
        self
    }

    pub fn autodestruct(&self) -> bool {
        self.autodestruct
    }

    pub fn set_autodestruct(&mut self, autodestruct: bool) {
        self.autodestruct = autodestruct;
    }

    #[must_use]
    pub fn with_autodestruct(mut self, autodestruct: bool) -> Self {
        self.autodestruct = autodestruct;
        self
    }

    pub fn emitting(&self) -> bool {
        self.emitting
    }

    pub fn set_emitting(&mut self, emitting: bool) {
        self.emitting = emitting;
    }

    #[must_use]
    pub fn with_emitting(mut self, emitting: bool) -> Self {
        self.emitting = emitting;
        self
    }

    /// Record the current world position when emitting and far enough from the
    /// newest trail point.
    pub(crate) fn record_position(&mut self, position: Vec3, current_time: f32) -> bool {
        self.record_interpolated_positions(position, current_time) > 0
    }

    fn record_interpolated_positions(&mut self, position: Vec3, current_time: f32) -> usize {
        if !self.emitting {
            self.state.sampling.reset();
            return 0;
        }
        if !position.is_finite() || !current_time.is_finite() {
            return 0;
        }

        let mut current = TrailPoint {
            position,
            timestamp: current_time,
        };
        let Some(previous) = self.state.sampling.last_sample.replace(current) else {
            self.state.sampling.distance_since_recorded = 0.0;
            return usize::from(self.state.ring_buffer.record(position, current_time, 0.0));
        };
        current.timestamp = current.timestamp.max(previous.timestamp);
        self.state.sampling.last_sample = Some(current);

        let segment = current.position - previous.position;
        let segment_length = segment.length();
        if !segment_length.is_finite() || segment_length <= f32::EPSILON {
            return 0;
        }

        let spacing = self.min_vertex_distance.max(0.0);
        if spacing <= f32::EPSILON {
            self.state.sampling.distance_since_recorded = 0.0;
            return usize::from(
                self.state
                    .ring_buffer
                    .record(current.position, current.timestamp, f32::EPSILON),
            );
        }

        let accumulated = self.state.sampling.distance_since_recorded + segment_length;
        let requested = (accumulated / spacing).floor() as usize;
        if requested == 0 {
            self.state.sampling.distance_since_recorded = accumulated;
            return 0;
        }
        if requested > MAX_TRAIL_SAMPLES_PER_UPDATE {
            for sample in 1..=MAX_TRAIL_SAMPLES_PER_UPDATE {
                let fraction = sample as f32 / MAX_TRAIL_SAMPLES_PER_UPDATE as f32;
                self.state.ring_buffer.record(
                    previous.position.lerp(current.position, fraction),
                    previous.timestamp + (current.timestamp - previous.timestamp) * fraction,
                    0.0,
                );
            }
            self.state.sampling.distance_since_recorded = 0.0;
            return MAX_TRAIL_SAMPLES_PER_UPDATE;
        }

        let first_distance = spacing - self.state.sampling.distance_since_recorded;
        for sample in 0..requested {
            let distance = first_distance + sample as f32 * spacing;
            let fraction = (distance / segment_length).clamp(0.0, 1.0);
            self.state.ring_buffer.record(
                previous.position.lerp(current.position, fraction),
                previous.timestamp + (current.timestamp - previous.timestamp) * fraction,
                0.0,
            );
        }
        self.state.sampling.distance_since_recorded = accumulated - requested as f32 * spacing;
        requested
    }

    /// Evict expired points and cache the partial lifetime-boundary point.
    pub(crate) fn evict_expired(&mut self, current_time: f32) -> Option<TrailPoint> {
        let lifetime = self.time.max(0.0);
        let deadline = current_time - lifetime;
        let previous_partial = self.state.partial_point;
        let evicted_partial = self
            .state
            .ring_buffer
            .evict(current_time, lifetime)
            .map(|(position, _)| TrailPoint {
                position,
                timestamp: deadline,
            });
        self.state.partial_point = evicted_partial.or_else(|| {
            let oldest = self.state.ring_buffer.active_points().next().copied()?;
            advance_partial_point(previous_partial?, oldest, deadline)
        });
        self.state.partial_point
    }

    /// Run one trail update step for the supplied world position.
    pub(crate) fn update_points(&mut self, position: Vec3, current_time: f32) -> TrailUpdate {
        let partial = self.evict_expired(current_time);
        let recorded_points = self.record_interpolated_positions(position, current_time);
        TrailUpdate {
            recorded: recorded_points > 0,
            recorded_points,
            partial,
        }
    }

    /// Rebuild the ribbon from the trail's points, oldest first, with the end
    /// width and colour at the oldest point and the start ones at the head.
    /// The camera plays no part: the GPU turns the ribbon to face each view
    /// it is drawn in.
    ///
    /// Returns true when the ribbon was rebuilt or cleared.
    pub(crate) fn rebuild_ribbon(&mut self, transform_z_axis: Vec3) -> bool {
        let mut points = Vec::with_capacity(self.state.ring_buffer.len() + 1);
        if let Some(partial) = self.state.partial_point {
            points.push(partial.position);
        }
        for point in self.state.ring_buffer.active_points() {
            if points
                .last()
                .is_none_or(|position| position.distance_squared(point.position) > f32::EPSILON)
            {
                points.push(point.position);
            }
        }
        if let Some(head) = self.state.sampling.last_sample
            && points
                .last()
                .is_none_or(|position| position.distance_squared(head.position) > f32::EPSILON)
        {
            points.push(head.position);
        }

        if points.len() < 2 {
            if self.state.ribbon.is_empty() {
                return false;
            }
            self.state.ribbon.clear();
            return true;
        }

        self.state.ribbon.rebuild(
            &points,
            RibbonShape {
                start_width: self.end_width,
                end_width: self.start_width,
                start_color: self.end_color.to_linear().to_array(),
                end_color: self.start_color.to_linear().to_array(),
                transform_z: transform_z_axis,
                alignment: self.alignment,
                texture_mode: self.texture_mode,
                corner_vertices: self.corner_vertices,
                end_cap_vertices: self.end_cap_vertices,
                closed: false,
            },
        );
        true
    }

    pub fn clear(&mut self) {
        self.state.partial_point = None;
        self.state.ring_buffer.clear();
        self.state.ribbon.clear();
        self.state.sampling.reset();
    }
}

fn advance_partial_point(previous: TrailPoint, oldest: TrailPoint, deadline: f32) -> Option<TrailPoint> {
    if previous.timestamp >= oldest.timestamp || deadline >= oldest.timestamp {
        return None;
    }
    if deadline <= previous.timestamp {
        return Some(previous);
    }

    let span = oldest.timestamp - previous.timestamp;
    if span <= 0.0 {
        return None;
    }

    let t = (deadline - previous.timestamp) / span;
    Some(TrailPoint {
        position: previous.position.lerp(oldest.position, t),
        timestamp: deadline,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailUpdate {
    pub recorded: bool,
    pub recorded_points: usize,
    pub partial: Option<TrailPoint>,
}

/// Sample TrailRenderer entity positions, evict expired points, and queue
/// autodestruct despawns when non-emitting trails have fully faded.
pub fn trail_renderer_update(
    mut trails: Query<'_, (Entity, &mut TrailRenderer, &WorldTransform3D), Active>,
    time: Option<Res<'_, Time>>,
    mut commands: Commands<'_>,
) {
    let current_time = time.map_or(0.0, |time| time.elapsed_time() as f32);

    for (entity, mut trail, transform) in trails.iter_mut() {
        trail.update_points(transform.position().to_glam(), current_time);
        if trail.autodestruct
            && !trail.emitting
            && trail.state.ring_buffer.is_empty()
            && trail.state.partial_point.is_none()
        {
            commands.despawn(entity);
        }
    }
}

/// Drop the recorded points of trails that became inactive, so a re-enabled
/// trail starts fresh instead of bridging the gap.
pub fn trail_renderer_clear_deactivated(
    mut trails: Query<'_, &mut TrailRenderer, IncludeInactive, Deactivated<TrailRenderer>>,
) {
    for (_, mut trail) in trails.iter_mut() {
        trail.clear();
    }
}

/// Rebuild every active trail's ribbon from its current points.
pub fn trail_renderer_rebuild_meshes(mut trails: Query<'_, (&mut TrailRenderer, &WorldTransform3D), Active>) {
    for (mut trail, transform) in trails.iter_mut() {
        let transform_z_axis = (transform.rotation().to_glam() * Vec3::Z).normalize_or_zero();
        trail.rebuild_ribbon(transform_z_axis);
    }
}

#[cfg(test)]
#[path = "tests/trail_renderer/mod.rs"]
mod tests;
