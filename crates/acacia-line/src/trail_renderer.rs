use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::{
    system::param::{Query, Res},
    Commands, Component, GlobalTransform3D,
};
use glam::Vec3;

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
    /// If true, destroy the entity when the trail fully fades and emission stops.
    pub autodestruct: bool,
    /// Whether new points are being recorded.
    pub emitting: bool,
    /// Interpolated oldest point at the lifetime boundary for smooth expiry.
    pub partial_point: Option<TrailPoint>,
    /// Ring buffer of recorded trail points.
    pub ring_buffer: TrailRingBuffer,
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
            autodestruct: false,
            emitting: true,
            partial_point: None,
            ring_buffer: TrailRingBuffer::default(),
        }
    }
}

impl TrailRendererData {
    /// Record the current world position when emitting and far enough from the
    /// newest trail point.
    pub fn record_position(&mut self, position: Vec3, current_time: f32) -> bool {
        if !self.emitting {
            return false;
        }
        self.ring_buffer
            .record(position, current_time, self.min_vertex_distance.max(0.0))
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
        let recorded = self.record_position(position, current_time);
        TrailUpdate { recorded, partial }
    }

    pub fn clear(&mut self) {
        self.partial_point = None;
        self.ring_buffer.clear();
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
    pub partial: Option<TrailPoint>,
}

/// Sample TrailRenderer3D entity positions, evict expired points, and queue
/// autodestruct despawns when non-emitting trails have fully faded.
pub fn trail_renderer_update(
    mut trails: Query<'_, (Entity, &mut TrailRendererData, &GlobalTransform3D)>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::{IntoSystem, System, World};

    #[test]
    fn component_name_matches_3d_public_api() {
        assert_eq!(TrailRendererData::name(), "TrailRenderer3D");
    }

    #[test]
    fn record_respects_min_distance() {
        let mut rb = TrailRingBuffer::new(16);
        assert!(rb.record(Vec3::ZERO, 0.0, 0.5));
        // Too close: should not record
        assert!(!rb.record(Vec3::new(0.1, 0.0, 0.0), 0.1, 0.5));
        // Far enough: should record
        assert!(rb.record(Vec3::new(1.0, 0.0, 0.0), 0.2, 0.5));
        assert_eq!(rb.len(), 2);
    }

    #[test]
    fn active_points_ordered_oldest_to_newest() {
        let mut rb = TrailRingBuffer::new(8);
        rb.record(Vec3::new(0.0, 0.0, 0.0), 0.0, 0.0);
        rb.record(Vec3::new(1.0, 0.0, 0.0), 1.0, 0.0);
        rb.record(Vec3::new(2.0, 0.0, 0.0), 2.0, 0.0);

        let points: Vec<_> = rb.active_points().collect();
        assert_eq!(points.len(), 3);
        assert_eq!(points[0].position, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(points[1].position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(points[2].position, Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn eviction_removes_old_points() {
        let mut rb = TrailRingBuffer::new(16);
        // Insert 10 points at timestamps 0.0..9.0
        for i in 0..10 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }
        assert_eq!(rb.len(), 10);

        // Evict with lifetime=3.0 at time=9.0 -> keep points with t >= 6.0
        rb.evict(9.0, 3.0);
        assert_eq!(rb.len(), 4); // timestamps 6,7,8,9

        let points: Vec<_> = rb.active_points().collect();
        assert_eq!(points[0].timestamp, 6.0);
        assert_eq!(points[3].timestamp, 9.0);
    }

    #[test]
    fn eviction_all_expired_empties_buffer() {
        let mut rb = TrailRingBuffer::new(16);
        for i in 0..5 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }

        // All points are older than lifetime at current_time=100
        rb.evict(100.0, 1.0);
        assert!(rb.is_empty());
    }

    #[test]
    fn eviction_partial_interpolation() {
        let mut rb = TrailRingBuffer::new(16);
        rb.record(Vec3::new(0.0, 0.0, 0.0), 0.0, 0.0);
        rb.record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

        // At time=1.5 with lifetime=1.0, deadline=0.5
        // Point at t=0.0 is expired, point at t=1.0 is alive.
        // Interpolation: t = (0.5 - 0.0) / (1.0 - 0.0) = 0.5
        let partial = rb.evict(1.5, 1.0);
        assert!(partial.is_some());
        let (pos, frac) = partial.unwrap();
        assert!((pos.x - 5.0).abs() < 1e-5);
        assert!((frac - 0.5).abs() < 1e-5);
        assert_eq!(rb.len(), 1);
    }

    #[test]
    fn ring_buffer_wraps_around() {
        let mut rb = TrailRingBuffer::new(4);
        // Fill to capacity
        for i in 0..4 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }
        assert_eq!(rb.len(), 4);

        // Evict oldest 2: deadline = 4.0 - 2.0 = 2.0
        // Points at t=0,1 are < 2.0 -> expired; t=2,3 remain
        rb.evict(4.0, 2.0);
        assert_eq!(rb.len(), 2);

        // Add 3 more (wraps around)
        for i in 4..7 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }

        let points: Vec<_> = rb.active_points().collect();
        assert_eq!(points.len(), 5);
        assert_eq!(points[0].position.x, 2.0);
        assert_eq!(points[4].position.x, 6.0);
    }

    #[test]
    fn clear_empties_buffer() {
        let mut rb = TrailRingBuffer::new(8);
        for i in 0..5 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }
        rb.clear();
        assert!(rb.is_empty());
        assert_eq!(rb.len(), 0);
    }

    #[test]
    fn grow_preserves_order() {
        // Start with capacity 4, fill it, then add more to trigger grow
        let mut rb = TrailRingBuffer::new(4);
        for i in 0..4 {
            rb.record(Vec3::new(i as f32, 0.0, 0.0), i as f32, 0.0);
        }
        // This should trigger grow
        rb.record(Vec3::new(4.0, 0.0, 0.0), 4.0, 0.0);
        assert_eq!(rb.len(), 5);

        let points: Vec<_> = rb.active_points().collect();
        for (i, p) in points.iter().enumerate() {
            assert_eq!(p.position.x, i as f32);
        }
    }

    #[test]
    fn trail_update_records_current_position() {
        let mut trail = TrailRendererData::default();
        assert!(trail.enabled);
        let update = trail.update_points(Vec3::new(1.0, 2.0, 3.0), 0.25);

        assert!(update.recorded);
        assert_eq!(trail.ring_buffer.len(), 1);
        let point = trail.ring_buffer.active_points().next().unwrap();
        assert_eq!(point.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(point.timestamp, 0.25);
    }

    #[test]
    fn trail_update_respects_emitting_flag() {
        let mut trail = TrailRendererData {
            emitting: false,
            ..Default::default()
        };

        let update = trail.update_points(Vec3::X, 1.0);

        assert!(!update.recorded);
        assert!(trail.ring_buffer.is_empty());
    }

    #[test]
    fn trail_update_evicts_expired_points_and_stores_partial() {
        let mut trail = TrailRendererData {
            time: 1.0,
            emitting: false,
            ..Default::default()
        };
        trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
        trail
            .ring_buffer
            .record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

        let update = trail.update_points(Vec3::ZERO, 1.5);

        let partial = update.partial.unwrap();
        assert!((partial.position.x - 5.0).abs() < 1e-5);
        assert!((partial.timestamp - 0.5).abs() < 1e-5);
        assert_eq!(trail.partial_point, Some(partial));
        assert_eq!(trail.ring_buffer.len(), 1);
    }

    #[test]
    fn trail_update_advances_partial_between_real_evictions() {
        let mut trail = TrailRendererData {
            time: 1.0,
            emitting: false,
            ..Default::default()
        };
        trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
        trail
            .ring_buffer
            .record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

        trail.update_points(Vec3::ZERO, 1.5);
        let update = trail.update_points(Vec3::ZERO, 1.75);

        let partial = update.partial.unwrap();
        assert!((partial.position.x - 7.5).abs() < 1e-5);
        assert!((partial.timestamp - 0.75).abs() < 1e-5);
        assert_eq!(trail.partial_point, Some(partial));
    }

    #[test]
    fn trail_update_clears_partial_when_boundary_reaches_oldest_point() {
        let mut trail = TrailRendererData {
            time: 1.0,
            emitting: false,
            ..Default::default()
        };
        trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
        trail
            .ring_buffer
            .record(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0);

        trail.update_points(Vec3::ZERO, 1.5);
        trail.update_points(Vec3::ZERO, 2.0);

        assert!(trail.partial_point.is_none());
        assert_eq!(trail.ring_buffer.len(), 1);
    }

    #[test]
    fn system_autodestructs_after_recorded_points_expire() {
        let mut world = World::new();
        world.register_component::<TrailRendererData>("TrailRenderer3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.insert_resource(Time::default());
        std::thread::sleep(std::time::Duration::from_millis(2));
        world.resource_mut::<Time>().update();
        let initial_time = world.resource::<Time>().total_secs() as f32;

        let entity = world.spawn();
        let mut trail = TrailRendererData {
            time: 0.001,
            autodestruct: true,
            emitting: false,
            ..Default::default()
        };
        trail
            .ring_buffer
            .record(Vec3::ZERO, initial_time - 0.0005, 0.0);
        world.add_component(entity, trail);
        world.add_component(entity, GlobalTransform3D::default());

        let mut system = trail_renderer_update.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);
        assert!(world.is_alive(entity));

        std::thread::sleep(std::time::Duration::from_millis(2));
        world.resource_mut::<Time>().update();
        system.run(&mut world);
        system.flush_commands(&mut world);

        assert!(!world.is_alive(entity));
    }

    #[test]
    fn system_skips_disabled_trails() {
        let mut world = World::new();
        world.register_component::<TrailRendererData>("TrailRenderer3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.insert_resource(Time::default());
        let entity = world.spawn();
        world.add_component(
            entity,
            TrailRendererData {
                enabled: false,
                ..Default::default()
            },
        );
        world.add_component(entity, GlobalTransform3D::default());

        let mut system = trail_renderer_update.into_system();
        system.initialize(&mut world);
        system.run(&mut world);

        let trail = world.get_component::<TrailRendererData>(entity).unwrap();
        assert!(trail.ring_buffer.is_empty());
    }

    #[test]
    fn clear_removes_ring_and_partial_points() {
        let mut trail = TrailRendererData::default();
        trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
        trail.partial_point = Some(TrailPoint {
            position: Vec3::X,
            timestamp: 0.5,
        });

        trail.clear();

        assert!(trail.ring_buffer.is_empty());
        assert!(trail.partial_point.is_none());
    }

    #[test]
    fn system_samples_transform_position() {
        let mut world = World::new();
        world.register_component::<TrailRendererData>("TrailRenderer3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let entity = world.spawn();
        world.add_component(entity, TrailRendererData::default());
        world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::new(2.0, 3.0, 4.0),
                ..Default::default()
            },
        );

        let mut system = trail_renderer_update.into_system();
        system.initialize(&mut world);
        system.run(&mut world);

        let trail = world.get_component::<TrailRendererData>(entity).unwrap();
        let point = trail.ring_buffer.active_points().next().unwrap();
        assert_eq!(point.position, Vec3::new(2.0, 3.0, 4.0));
    }

    #[test]
    fn system_autodestructs_empty_non_emitting_trail() {
        let mut world = World::new();
        world.register_component::<TrailRendererData>("TrailRenderer3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            TrailRendererData {
                autodestruct: true,
                emitting: false,
                ..Default::default()
            },
        );
        world.add_component(entity, GlobalTransform3D::default());

        let mut system = trail_renderer_update.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);

        assert!(!world.is_alive(entity));
    }
}
