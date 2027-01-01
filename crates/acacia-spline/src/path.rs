//! The math both spline dimensions share, over a slice of points: each segment's
//! [`CubicSegment`], lengths, lookups by fraction and by distance, the nearest point and
//! splitting a segment.

use alloc::vec::Vec;

use acacia_curve::engine::{CubicSegment, SegmentPoint, catmull_rom_handle};

use crate::point::SplineTangentMode;

/// The most points a spline holds.
pub const MAX_SPLINE_POINTS: usize = 1 << 16;

/// A spline's vector type: `Vector2` or `Vector3`.
pub(crate) trait Vector: SegmentPoint<Scalar = f32> + Default + PartialEq {
    fn dot(self, other: Self) -> f32;

    fn length(self) -> f32 {
        libm::sqrtf(self.dot(self))
    }
}

/// What the shared math reads from and writes to a spline point.
pub(crate) trait Knot: Copy {
    type Vector: Vector;

    fn position(&self) -> Self::Vector;
    fn in_tangent(&self) -> Self::Vector;
    fn out_tangent(&self) -> Self::Vector;
    fn mode(&self) -> SplineTangentMode;
    fn is_finite(&self) -> bool;
    fn with_tangents(self, mode: SplineTangentMode, in_tangent: Self::Vector, out_tangent: Self::Vector) -> Self;
    /// `point` with the values that blend from `start` to `end` taken at `u`.
    fn between(start: &Self, end: &Self, u: f32, point: Self) -> Self;
    /// A linear point at `position`.
    fn at(position: Self::Vector) -> Self;
}

/// How many segments `point_count` points form: one fewer than the points when open, as
/// many as the points when closed, and none below two points.
pub(crate) fn segment_count(point_count: usize, closed: bool) -> usize {
    match point_count {
        0 | 1 => 0,
        count if closed => count,
        count => count - 1,
    }
}

/// The segment a fraction falls in and the parameter inside it, or `None` without a
/// segment. A non-finite fraction reads as `0`.
pub(crate) fn locate(point_count: usize, closed: bool, fraction: f32) -> Option<(usize, f32)> {
    let count = segment_count(point_count, closed);
    if count == 0 {
        return None;
    }
    let fraction = if !fraction.is_finite() {
        0.0
    } else if closed {
        wrap(fraction, 1.0)
    } else {
        fraction.clamp(0.0, 1.0)
    };
    let scaled = fraction * count as f32;
    let segment = (scaled as usize).min(count - 1);
    Some((segment, (scaled - segment as f32).clamp(0.0, 1.0)))
}

/// `value` brought into `0..period` by whole periods.
fn wrap(value: f32, period: f32) -> f32 {
    let wrapped = libm::fmodf(value, period);
    if wrapped < 0.0 { wrapped + period } else { wrapped }
}

/// Gauss-Legendre nodes on `0..1` from the centre, and their weights, for eight points.
const GAUSS_NODES: [f32; 4] = [0.183_434_64, 0.525_532_4, 0.796_666_5, 0.960_289_86];
const GAUSS_WEIGHTS: [f32; 4] = [0.362_683_78, 0.313_706_65, 0.222_381_03, 0.101_228_54];
/// Coarse samples per segment before the nearest point is refined.
const NEAREST_SAMPLES: u32 = 16;
/// Golden-section steps that narrow the nearest point inside one coarse step.
const NEAREST_STEPS: u32 = 32;
/// The most Newton steps that polish the nearest point.
const NEWTON_STEPS: u32 = 4;

/// The length of `segment` from parameter `from` to `to`: eight-point Gauss-Legendre over
/// each half.
pub(crate) fn arc_length<V: Vector>(segment: &CubicSegment<V>, from: f32, to: f32) -> f32 {
    let middle = (from + to) * 0.5;
    gauss(segment, from, middle) + gauss(segment, middle, to)
}

fn gauss<V: Vector>(segment: &CubicSegment<V>, from: f32, to: f32) -> f32 {
    let half = (to - from) * 0.5;
    let centre = (from + to) * 0.5;
    let sum: f32 = GAUSS_NODES
        .iter()
        .zip(GAUSS_WEIGHTS)
        .map(|(node, weight)| {
            weight
                * (segment.derivative(centre - half * node).length()
                    + segment.derivative(centre + half * node).length())
        })
        .sum();
    sum * half
}

/// The parameter of `segment`, `length` long, at which its arc length reaches `target`.
fn parameter_at_length<V: Vector>(segment: &CubicSegment<V>, target: f32, length: f32) -> f32 {
    if length <= 0.0 || target <= 0.0 {
        return 0.0;
    }
    if target >= length {
        return 1.0;
    }
    let tolerance = length * 1e-5;
    let mut u = target / length;
    for _ in 0..8 {
        let miss = arc_length(segment, 0.0, u) - target;
        if miss.abs() <= tolerance {
            return u;
        }
        let speed = segment.derivative(u).length();
        if speed <= tolerance {
            break;
        }
        u = (u - miss / speed).clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        u = (low + high) * 0.5;
        if arc_length(segment, 0.0, u) < target {
            low = u;
        } else {
            high = u;
        }
    }
    (low + high) * 0.5
}

/// The unit direction `segment` travels in at `u`. Where the segment pauses, as at a
/// handle that sits on its point, the direction just inside the segment stands in; a
/// segment that never moves has the zero direction.
pub(crate) fn direction<V: Vector>(segment: &CubicSegment<V>, u: f32) -> V {
    let [p0, p1, p2, p3] = segment.points;
    let scale = (p1 - p0).length() + (p2 - p1).length() + (p3 - p2).length();
    if scale <= 0.0 {
        return V::default();
    }
    let still = |vector: V| vector.length() <= scale * 1e-6;
    let mut velocity = segment.derivative(u);
    if still(velocity) {
        velocity = segment.derivative(if u < 0.5 { u + 1e-3 } else { u - 1e-3 });
    }
    if still(velocity) {
        velocity = p3 - p0;
    }
    if still(velocity) {
        return V::default();
    }
    velocity / velocity.length()
}

/// The nearest place on a spline to a position.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Nearest<V> {
    pub segment: usize,
    pub u: f32,
    pub position: V,
    pub distance: f32,
}

/// A spline's points and whether it closes, read through the tangent modes.
pub(crate) struct Path<'a, K> {
    points: &'a [K],
    closed: bool,
}

impl<'a, K: Knot> Path<'a, K> {
    pub fn new(points: &'a [K], closed: bool) -> Self {
        Self { points, closed }
    }

    pub fn segment_count(&self) -> usize {
        segment_count(self.points.len(), self.closed)
    }

    /// The fraction at parameter `u` of `segment`.
    pub fn fraction(&self, segment: usize, u: f32) -> f32 {
        (segment as f32 + u) / self.segment_count() as f32
    }

    fn previous(&self, index: usize) -> Option<usize> {
        match index {
            0 if self.closed && self.points.len() > 1 => Some(self.points.len() - 1),
            0 => None,
            index => Some(index - 1),
        }
    }

    fn next(&self, index: usize) -> Option<usize> {
        if index + 1 < self.points.len() {
            Some(index + 1)
        } else if self.closed && self.points.len() > 1 {
            Some(0)
        } else {
            None
        }
    }

    fn position(&self, index: usize) -> K::Vector {
        self.points[index].position()
    }

    /// The handle a linear point turns toward `neighbour`: a third of the way along a
    /// straight segment to another linear point, on the point itself otherwise.
    fn linear_handle(&self, index: usize, neighbour: Option<usize>) -> K::Vector {
        match neighbour {
            Some(other) if self.points[other].mode() == SplineTangentMode::Linear => {
                (self.position(other) - self.position(index)) / 3.0
            }
            _ => K::Vector::default(),
        }
    }

    /// The outgoing handle an auto point takes from its neighbours; an open end stands in
    /// for its missing neighbour.
    fn auto_handle(&self, index: usize) -> K::Vector {
        let here = self.position(index);
        let previous = self.previous(index).map_or(here, |other| self.position(other));
        let next = self.next(index).map_or(here, |other| self.position(other));
        catmull_rom_handle(previous, next)
    }

    /// The in and out handles of a continuous point, turned onto one line through the
    /// point: each keeps its length and both take the direction halfway between the two
    /// tangents, so swapping them runs the same curve backwards. Tangents that already
    /// oppose, a zero one beside any other, and two that point the same way read as they
    /// are.
    fn continuous_handles(&self, index: usize) -> [K::Vector; 2] {
        let point = &self.points[index];
        let (arriving, leaving) = (point.in_tangent(), point.out_tangent());
        let (in_length, out_length) = (arriving.length(), leaving.length());
        let lengths = in_length * out_length;
        if lengths <= 0.0 || arriving.dot(leaving) <= -lengths * (1.0 - 1e-6) {
            return [arriving, leaving];
        }
        let between = leaving / out_length - arriving / in_length;
        let size = between.length();
        if size <= 1e-6 {
            return [arriving, leaving];
        }
        let direction = between / size;
        [direction * -in_length, direction * out_length]
    }

    /// The offset from point `index` to the handle of the segment it starts.
    pub fn out_handle(&self, index: usize) -> K::Vector {
        let point = &self.points[index];
        match point.mode() {
            SplineTangentMode::Linear => self.linear_handle(index, self.next(index)),
            SplineTangentMode::Auto => self.auto_handle(index),
            SplineTangentMode::Continuous => self.continuous_handles(index)[1],
            SplineTangentMode::Broken => point.out_tangent(),
        }
    }

    /// The offset from point `index` to the handle of the segment it ends.
    pub fn in_handle(&self, index: usize) -> K::Vector {
        let point = &self.points[index];
        match point.mode() {
            SplineTangentMode::Linear => self.linear_handle(index, self.previous(index)),
            SplineTangentMode::Auto => self.auto_handle(index) * -1.0,
            SplineTangentMode::Continuous => self.continuous_handles(index)[0],
            SplineTangentMode::Broken => point.in_tangent(),
        }
    }

    /// The point segment `segment` ends at.
    pub fn end_of(&self, segment: usize) -> usize {
        (segment + 1) % self.points.len()
    }

    /// The Bezier segment from point `segment` to the next.
    pub fn segment(&self, segment: usize) -> CubicSegment<K::Vector> {
        let end = self.end_of(segment);
        let (from, to) = (self.position(segment), self.position(end));
        CubicSegment::new([from, from + self.out_handle(segment), to + self.in_handle(end), to])
    }

    /// The length of each segment, in order.
    pub fn segment_lengths(&self) -> Vec<f32> {
        (0..self.segment_count())
            .map(|segment| arc_length(&self.segment(segment), 0.0, 1.0))
            .collect()
    }

    pub fn length(&self) -> f32 {
        self.segment_lengths().into_iter().sum()
    }

    /// The segment and parameter `distance` along the spline reaches, or `None` without a
    /// segment. A non-finite distance reads as `0`.
    pub fn locate_distance(&self, distance: f32) -> Option<(usize, f32)> {
        let lengths = self.segment_lengths();
        let total: f32 = lengths.iter().sum();
        if lengths.is_empty() {
            return None;
        }
        if total <= 0.0 || !distance.is_finite() {
            return Some((0, 0.0));
        }
        let mut remaining = if self.closed {
            wrap(distance, total)
        } else {
            distance.clamp(0.0, total)
        };
        let last = lengths.len() - 1;
        for (segment, &length) in lengths.iter().enumerate() {
            if remaining <= length || segment == last {
                let u = parameter_at_length(&self.segment(segment), remaining.min(length), length);
                return Some((segment, u));
            }
            remaining -= length;
        }
        None
    }

    /// The nearest place on the spline to `target`, or `None` without a segment.
    pub fn nearest(&self, target: K::Vector) -> Option<Nearest<K::Vector>> {
        let mut best: Option<Nearest<K::Vector>> = None;
        for segment in 0..self.segment_count() {
            let curve = self.segment(segment);
            let (u, distance) = nearest_on(&curve, target);
            if best.is_none_or(|best| distance < best.distance) {
                best = Some(Nearest {
                    segment,
                    u,
                    position: curve.value(u),
                    distance,
                });
            }
        }
        best
    }

    /// The points with one inserted at parameter `u` of `segment`, right after the point
    /// the segment starts at, tracing the same curve.
    ///
    /// A straight segment between two linear points takes a linear point. Any other
    /// segment is split by de Casteljau: the new point is continuous, the two ends keep
    /// their modes with their handles shortened, and an auto end turns continuous with the
    /// tangents it had, which would otherwise follow its new neighbour.
    pub fn split(&self, segment: usize, u: f32) -> Vec<K> {
        let end_index = self.end_of(segment);
        let (start, end) = (self.points[segment], self.points[end_index]);
        let mut points = self.points.to_vec();
        let linear = SplineTangentMode::Linear;
        let inserted = if start.mode() == linear && end.mode() == linear {
            let position = start.position() + (end.position() - start.position()) * u;
            K::between(&start, &end, u, K::at(position))
        } else {
            let (before, after) = self.segment(segment).split(u);
            let [p0, p01, p012, middle] = before.points;
            let [_, p123, p23, p3] = after.points;
            let continuous = SplineTangentMode::Continuous;
            points[segment] = match start.mode() {
                SplineTangentMode::Linear => start,
                SplineTangentMode::Auto => start.with_tangents(continuous, self.in_handle(segment), p01 - p0),
                mode => start.with_tangents(mode, self.in_handle(segment), p01 - p0),
            };
            points[end_index] = match end.mode() {
                SplineTangentMode::Linear => end,
                SplineTangentMode::Auto => end.with_tangents(continuous, p23 - p3, self.out_handle(end_index)),
                mode => end.with_tangents(mode, p23 - p3, self.out_handle(end_index)),
            };
            let point = K::at(middle).with_tangents(continuous, p012 - middle, p123 - middle);
            K::between(&start, &end, u, point)
        };
        points.insert(segment + 1, inserted);
        points
    }
}

/// The parameter of `curve` nearest `target` and the distance there: the best of evenly
/// spaced samples, narrowed by golden-section search across the samples beside it, then
/// polished by Newton steps on where the distance stops falling while they bring it closer
/// to stopping.
fn nearest_on<V: Vector>(curve: &CubicSegment<V>, target: V) -> (f32, f32) {
    let distance_squared = |u: f32| {
        let offset = curve.value(u) - target;
        offset.dot(offset)
    };
    // Half the derivative of the squared distance: negative while the curve closes in.
    let approach = |u: f32| (curve.value(u) - target).dot(curve.derivative(u));
    let step = 1.0 / NEAREST_SAMPLES as f32;
    let (mut best_u, mut best) = (0.0, distance_squared(0.0));
    for sample in 1..=NEAREST_SAMPLES {
        let u = sample as f32 * step;
        let candidate = distance_squared(u);
        if candidate < best {
            (best_u, best) = (u, candidate);
        }
    }

    const RATIO: f32 = 0.618_034;
    let (mut low, mut high) = ((best_u - step).max(0.0), (best_u + step).min(1.0));
    let mut left = high - (high - low) * RATIO;
    let mut right = low + (high - low) * RATIO;
    let (mut at_left, mut at_right) = (distance_squared(left), distance_squared(right));
    for _ in 0..NEAREST_STEPS {
        if at_left < at_right {
            (high, right, at_right) = (right, left, at_left);
            left = high - (high - low) * RATIO;
            at_left = distance_squared(left);
        } else {
            (low, left, at_left) = (left, right, at_right);
            right = low + (high - low) * RATIO;
            at_right = distance_squared(right);
        }
    }
    let mut u = (low + high) * 0.5;
    if distance_squared(u) > best {
        u = best_u;
    }

    let (low, high) = ((best_u - step).max(0.0), (best_u + step).min(1.0));
    for _ in 0..NEWTON_STEPS {
        let slope = approach(u);
        let velocity = curve.derivative(u);
        let curvature = velocity.dot(velocity) + (curve.value(u) - target).dot(curve.second_derivative(u));
        if slope == 0.0 || curvature <= 0.0 {
            break;
        }
        let next = (u - slope / curvature).clamp(low, high);
        if approach(next).abs() >= slope.abs() {
            break;
        }
        u = next;
    }
    (u, libm::sqrtf(distance_squared(u)))
}
