use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::{
    system::param::{Query, Res},
    Active, Commands, Component, Deactivated, GlobalTransform3D, IncludeInactive,
};
use glam::Vec3;

use crate::line_renderer::{active_camera_position, LineMeshCache};
use crate::mesh_gen::{
    generate_ribbon_with_options, interpolate_colors, interpolate_widths, RibbonOptions,
};
use crate::types::{LineAlignment, TextureMode};

const MAX_TRAIL_SAMPLES_PER_UPDATE: usize = 4096;

/// A single recorded trail point with position and timestamp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailPoint {
    pub position: Vec3,
    /// Engine time (seconds) when this point was recorded.
    pub timestamp: f32,
}

/// Fixed-capacity ring buffer for trail points.
#[derive(Debug, Clone)]
pub struct TrailRingBuffer {
    buffer: Vec<TrailPoint>,
    head: usize,
    count: usize,
}

impl TrailRingBuffer {
    /// Create a new ring buffer with the given capacity.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(4);
        Self {
            buffer: vec![
                TrailPoint {
                    position: Vec3::ZERO,
                    timestamp: 0.0,
                };
                capacity
            ],
            head: 0,
            count: 0,
        }
    }

    /// Number of active points in the buffer.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Capacity of the buffer.
    pub fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// The tail index (oldest point).
    fn tail(&self) -> usize {
        if self.count == 0 {
            return 0;
        }
        // head points to next write slot; oldest = (head - count) mod capacity
        (self.head + self.buffer.len() - self.count) % self.buffer.len()
    }

    /// Record a new point if distance from the last point is >= min_vertex_distance.
    /// Returns true if a point was actually added.
    pub fn record(&mut self, position: Vec3, timestamp: f32, min_vertex_distance: f32) -> bool {
        if self.count > 0 {
            let last_idx = (self.head + self.buffer.len() - 1) % self.buffer.len();
            let dist = self.buffer[last_idx].position.distance(position);
            if dist < min_vertex_distance {
                return false;
            }
        }

        // Grow if full (double capacity)
        if self.count == self.buffer.len() {
            self.grow();
        }

        self.buffer[self.head] = TrailPoint {
            position,
            timestamp,
        };
        self.head = (self.head + 1) % self.buffer.len();
        self.count += 1;
        true
    }

    /// Double the capacity, linearizing the ring buffer.
    fn grow(&mut self) {
        let old_cap = self.buffer.len();
        let new_cap = old_cap * 2;
        let mut new_buf = vec![
            TrailPoint {
                position: Vec3::ZERO,
                timestamp: 0.0,
            };
            new_cap
        ];

        // Copy in order: oldest to newest
        let tail = self.tail();
        for (i, slot) in new_buf.iter_mut().enumerate().take(self.count) {
            *slot = self.buffer[(tail + i) % old_cap];
        }

        self.buffer = new_buf;
        self.head = self.count;
    }

    /// Evict points older than `lifetime` seconds relative to `current_time`.
    /// Returns the interpolated position/fraction of the partially-expired oldest
    /// point, if any.
    pub fn evict(&mut self, current_time: f32, lifetime: f32) -> Option<(Vec3, f32)> {
        let deadline = current_time - lifetime;
        let mut partial = None;

        while self.count > 0 {
            let tail = self.tail();
            let point = &self.buffer[tail];

            if point.timestamp >= deadline {
                // This point is still alive. Check for partial fade.
                break;
            }

            // This point is fully expired. Check if there's a next point for
            // partial interpolation before removing.
            if self.count > 1 {
                let next_idx = (tail + 1) % self.buffer.len();
                let next = &self.buffer[next_idx];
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
            self.count -= 1;
        }

        partial
    }

    /// Iterate over active points from oldest to newest.
    pub fn active_points(&self) -> TrailPointIter<'_> {
        TrailPointIter {
            buffer: &self.buffer,
            tail: self.tail(),
            remaining: self.count,
        }
    }

    /// Remove all points.
    pub fn clear(&mut self) {
        self.count = 0;
        self.head = 0;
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
    buffer: &'a [TrailPoint],
    tail: usize,
    remaining: usize,
}

impl<'a> Iterator for TrailPointIter<'a> {
    type Item = &'a TrailPoint;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let idx = self.tail;
        self.tail = (self.tail + 1) % self.buffer.len();
        self.remaining -= 1;
        Some(&self.buffer[idx])
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<'a> ExactSizeIterator for TrailPointIter<'a> {}

/// Trail renderer component. Automatically records trail points as the entity
/// moves and renders a fading ribbon behind it.
#[derive(Debug, Clone)]
pub struct TrailRendererData {
    /// Whether this renderer updates and emits trail draw data.
    pub enabled: bool,
    /// Duration in seconds that each trail point persists.
    pub time: f32,
    /// Minimum world-space distance before a new point is recorded.
    pub min_vertex_distance: f32,
    /// Width at the newest end of the trail.
    pub start_width: f32,
    /// Width at the oldest (fading) end of the trail.
    pub end_width: f32,
    /// RGBA color at the newest end.
    pub start_color: [f32; 4],
    /// RGBA color at the oldest end.
    pub end_color: [f32; 4],
    /// Number of smoothing subdivisions at corners.
    pub corner_vertices: u32,
    /// Number of rounded end-cap subdivisions.
    pub end_cap_vertices: u32,
    /// How the trail ribbon is oriented.
    pub alignment: LineAlignment,
    /// How UV.x is generated along the trail.
    pub texture_mode: TextureMode,
    /// If true, destroy the entity when the trail fully fades and emission stops.
    pub autodestruct: bool,
    /// Whether new points are being recorded.
    pub emitting: bool,
    /// Interpolated oldest point at the lifetime boundary for smooth expiry.
    pub partial_point: Option<TrailPoint>,
    /// Ring buffer of recorded trail points.
    pub ring_buffer: TrailRingBuffer,
    /// Cached CPU ribbon mesh generated during `PreRender`.
    pub mesh: LineMeshCache,
    /// Movement sampling state retained between frames.
    pub sampling: TrailSamplingState,
}

impl Component for TrailRendererData {
    fn name() -> &'static str {
        "TrailRenderer3D"
    }
}

impl Default for TrailRendererData {
    fn default() -> Self {
        Self {
            enabled: true,
            time: 5.0,
            min_vertex_distance: 0.1,
            start_width: 1.0,
            end_width: 1.0,
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 1.0],
            corner_vertices: 0,
            end_cap_vertices: 0,
            alignment: LineAlignment::View,
            texture_mode: TextureMode::Stretch,
            autodestruct: false,
            emitting: true,
            partial_point: None,
            ring_buffer: TrailRingBuffer::default(),
            mesh: LineMeshCache::default(),
            sampling: TrailSamplingState::default(),
        }
    }
}

impl TrailRendererData {
    /// Record the current world position when emitting and far enough from the
    /// newest trail point.
    pub fn record_position(&mut self, position: Vec3, current_time: f32) -> bool {
        self.record_interpolated_positions(position, current_time) > 0
    }

    fn record_interpolated_positions(&mut self, position: Vec3, current_time: f32) -> usize {
        if !self.emitting {
            self.sampling.reset();
            return 0;
        }
        if !position.is_finite() || !current_time.is_finite() {
            return 0;
        }

        let mut current = TrailPoint {
            position,
            timestamp: current_time,
        };
        let Some(previous) = self.sampling.last_sample.replace(current) else {
            self.sampling.distance_since_recorded = 0.0;
            return usize::from(self.ring_buffer.record(position, current_time, 0.0));
        };
        current.timestamp = current.timestamp.max(previous.timestamp);
        self.sampling.last_sample = Some(current);

        let segment = current.position - previous.position;
        let segment_length = segment.length();
        if !segment_length.is_finite() || segment_length <= f32::EPSILON {
            return 0;
        }

        let spacing = self.min_vertex_distance.max(0.0);
        if spacing <= f32::EPSILON {
            self.sampling.distance_since_recorded = 0.0;
            return usize::from(self.ring_buffer.record(
                current.position,
                current.timestamp,
                f32::EPSILON,
            ));
        }

        let accumulated = self.sampling.distance_since_recorded + segment_length;
        let requested = (accumulated / spacing).floor() as usize;
        if requested == 0 {
            self.sampling.distance_since_recorded = accumulated;
            return 0;
        }
        if requested > MAX_TRAIL_SAMPLES_PER_UPDATE {
            for sample in 1..=MAX_TRAIL_SAMPLES_PER_UPDATE {
                let fraction = sample as f32 / MAX_TRAIL_SAMPLES_PER_UPDATE as f32;
                self.ring_buffer.record(
                    previous.position.lerp(current.position, fraction),
                    previous.timestamp + (current.timestamp - previous.timestamp) * fraction,
                    0.0,
                );
            }
            self.sampling.distance_since_recorded = 0.0;
            return MAX_TRAIL_SAMPLES_PER_UPDATE;
        }

        let first_distance = spacing - self.sampling.distance_since_recorded;
        for sample in 0..requested {
            let distance = first_distance + sample as f32 * spacing;
            let fraction = (distance / segment_length).clamp(0.0, 1.0);
            self.ring_buffer.record(
                previous.position.lerp(current.position, fraction),
                previous.timestamp + (current.timestamp - previous.timestamp) * fraction,
                0.0,
            );
        }
        self.sampling.distance_since_recorded = accumulated - requested as f32 * spacing;
        requested
    }

    /// Evict expired points and cache the partial lifetime-boundary point.
    pub fn evict_expired(&mut self, current_time: f32) -> Option<TrailPoint> {
        let lifetime = self.time.max(0.0);
        let deadline = current_time - lifetime;
        let previous_partial = self.partial_point;
        let evicted_partial =
            self.ring_buffer
                .evict(current_time, lifetime)
                .map(|(position, _)| TrailPoint {
                    position,
                    timestamp: deadline,
                });
        self.partial_point = evicted_partial.or_else(|| {
            let oldest = self.ring_buffer.active_points().next().copied()?;
            advance_partial_point(previous_partial?, oldest, deadline)
        });
        self.partial_point
    }

    /// Run one trail update step for the supplied world position.
    pub fn update_points(&mut self, position: Vec3, current_time: f32) -> TrailUpdate {
        let partial = self.evict_expired(current_time);
        let recorded_points = self.record_interpolated_positions(position, current_time);
        TrailUpdate {
            recorded: recorded_points > 0,
            recorded_points,
            partial,
        }
    }

    pub fn rebuild_mesh(&mut self, camera_position: Vec3, transform_z_axis: Vec3) -> bool {
        let mut points = Vec::with_capacity(self.ring_buffer.len() + 1);
        if let Some(partial) = self.partial_point {
            points.push(partial.position);
        }
        for point in self.ring_buffer.active_points() {
            if points
                .last()
                .is_none_or(|position| position.distance_squared(point.position) > f32::EPSILON)
            {
                points.push(point.position);
            }
        }
        if let Some(head) = self.sampling.last_sample {
            if points
                .last()
                .is_none_or(|position| position.distance_squared(head.position) > f32::EPSILON)
            {
                points.push(head.position);
            }
        }

        if points.len() < 2 {
            if self.mesh.is_empty() {
                return false;
            }
            self.mesh.clear();
            self.mesh.generation = self.mesh.generation.wrapping_add(1);
            return true;
        }

        let widths = interpolate_widths(&points, self.end_width, self.start_width);
        let colors = interpolate_colors(&points, &self.end_color, &self.start_color);
        let (vertices, indices) = generate_ribbon_with_options(
            &points,
            &widths,
            &colors,
            camera_position,
            transform_z_axis,
            self.alignment,
            self.texture_mode,
            RibbonOptions {
                corner_vertices: self.corner_vertices,
                end_cap_vertices: self.end_cap_vertices,
                closed: false,
            },
        );
        self.mesh.vertices = vertices;
        self.mesh.indices = indices;
        self.mesh.generation = self.mesh.generation.wrapping_add(1);
        true
    }

    pub fn clear(&mut self) {
        self.partial_point = None;
        self.ring_buffer.clear();
        self.mesh.clear();
        self.mesh.generation = self.mesh.generation.wrapping_add(1);
        self.sampling.reset();
    }
}

fn advance_partial_point(
    previous: TrailPoint,
    oldest: TrailPoint,
    deadline: f32,
) -> Option<TrailPoint> {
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

/// Sample TrailRenderer3D entity positions, evict expired points, and queue
/// autodestruct despawns when non-emitting trails have fully faded.
pub fn trail_renderer_update(
    mut trails: Query<'_, (Entity, &mut TrailRendererData, &GlobalTransform3D), Active>,
    time: Option<Res<'_, Time>>,
    mut commands: Commands<'_>,
) {
    let current_time = time.map_or(0.0, |time| time.total_secs() as f32);

    for (entity, trail, transform) in trails.iter_mut() {
        if !trail.enabled {
            continue;
        }
        trail.update_points(transform.position, current_time);
        if trail.autodestruct
            && !trail.emitting
            && trail.ring_buffer.is_empty()
            && trail.partial_point.is_none()
        {
            commands.despawn(entity);
        }
    }
}

/// Drop the recorded points of trails that became inactive, so a re-enabled
/// trail starts fresh instead of bridging the gap.
pub fn trail_renderer_clear_deactivated(
    mut trails: Query<'_, &mut TrailRendererData, IncludeInactive, Deactivated<TrailRendererData>>,
) {
    for (_, trail) in trails.iter_mut() {
        trail.clear();
    }
}

pub fn trail_renderer_rebuild_meshes(
    mut trails: Query<'_, (&mut TrailRendererData, &GlobalTransform3D), Active>,
    cameras: Query<'_, (Entity, &acacia_render3d::Camera3D, &GlobalTransform3D), Active>,
) {
    let camera_position = active_camera_position(cameras);
    for (trail, transform) in trails.iter_mut() {
        if !trail.enabled {
            continue;
        }
        let transform_z_axis = (transform.rotation * Vec3::Z).normalize_or_zero();
        trail.rebuild_mesh(camera_position, transform_z_axis);
    }
}

#[cfg(test)]
#[path = "tests/trail_renderer/mod.rs"]
mod tests;
