use crate::{Speaker, SpeakerLayout};
use glam::{Mat3, Vec3};

const EPSILON: f32 = 1e-5;

#[derive(Debug)]
struct Point {
    channel: usize,
    direction: Vec3,
}

#[derive(Debug)]
struct Triangle {
    points: [usize; 3],
    inverse: Mat3,
}

#[derive(Debug)]
pub(crate) struct SpeakerPanner {
    points: Vec<Point>,
    triangles: Vec<Triangle>,
    pairs: Vec<[usize; 2]>,
}

impl SpeakerPanner {
    pub(crate) fn new(layout: &SpeakerLayout) -> Self {
        let mut ordered: Vec<_> = layout
            .speakers()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(channel, speaker)| (channel, *speaker))
            .collect();
        ordered.sort_unstable_by_key(|(_, speaker)| *speaker as u8);
        let has_rears = ordered
            .iter()
            .any(|(_, speaker)| matches!(speaker, Speaker::BackLeft | Speaker::BackRight));
        let points: Vec<_> = ordered
            .into_iter()
            .filter_map(|(channel, speaker)| {
                position(speaker, has_rears).map(|direction| Point { channel, direction })
            })
            .collect();
        let triangles = triangles(&points);
        let mut floor: Vec<_> = points
            .iter()
            .enumerate()
            .filter(|(_, point)| point.direction.y.abs() < EPSILON)
            .map(|(index, point)| (index, point.direction.x.atan2(point.direction.z)))
            .collect();
        floor.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut pairs = Vec::new();
        if floor.len() >= 2 {
            for index in 0..floor.len() {
                let next = (index + 1) % floor.len();
                let width = (floor[next].1 - floor[index].1).rem_euclid(std::f32::consts::TAU);
                if width > EPSILON && width < std::f32::consts::PI - EPSILON {
                    pairs.push([floor[index].0, floor[next].0]);
                }
            }
        }
        Self {
            points,
            triangles,
            pairs,
        }
    }

    pub(crate) fn gains(&self, direction: Vec3) -> [f32; 18] {
        let direction = direction.try_normalize().unwrap_or(Vec3::Z);
        let mut output = [0.0; 18];
        for triangle in &self.triangles {
            let gains = triangle.inverse * direction;
            if gains.min_element() >= -EPSILON {
                let gains = gains.max(Vec3::ZERO).normalize_or_zero();
                for (index, gain) in triangle.points.into_iter().zip(gains.to_array()) {
                    output[self.points[index].channel] = gain;
                }
                return output;
            }
        }
        if direction.x * direction.x + direction.z * direction.z > EPSILON * EPSILON {
            for &[left, right] in &self.pairs {
                let a = self.points[left].direction;
                let b = self.points[right].direction;
                let determinant = a.x * b.z - b.x * a.z;
                let gain_a = (direction.x * b.z - b.x * direction.z) / determinant;
                let gain_b = (a.x * direction.z - direction.x * a.z) / determinant;
                if gain_a >= -EPSILON && gain_b >= -EPSILON {
                    let gains =
                        glam::Vec2::new(gain_a.max(0.0), gain_b.max(0.0)).normalize_or_zero();
                    output[self.points[left].channel] = gains.x;
                    output[self.points[right].channel] = gains.y;
                    return output;
                }
            }
        }
        let nearest = self
            .points
            .iter()
            .map(|point| point.direction.dot(direction))
            .fold(f32::NEG_INFINITY, f32::max);
        let count = self
            .points
            .iter()
            .filter(|point| point.direction.dot(direction) >= nearest - EPSILON)
            .count();
        if count != 0 {
            let gain = 1.0 / (count as f32).sqrt();
            for point in &self.points {
                if point.direction.dot(direction) >= nearest - EPSILON {
                    output[point.channel] = gain;
                }
            }
        }
        output
    }
}

fn triangles(points: &[Point]) -> Vec<Triangle> {
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for a in 0..points.len() {
        for b in a + 1..points.len() {
            for c in b + 1..points.len() {
                let first = points[a].direction;
                let Some(mut normal) = (points[b].direction - first)
                    .cross(points[c].direction - first)
                    .try_normalize()
                else {
                    continue;
                };
                if normal.dot(first) < 0.0 {
                    normal = -normal;
                }
                let distance = normal.dot(first);
                if distance < EPSILON
                    || points
                        .iter()
                        .any(|point| normal.dot(point.direction) > distance + EPSILON)
                {
                    continue;
                }
                let face: Vec<usize> = points
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| (normal.dot(point.direction) - distance).abs() <= EPSILON)
                    .map(|(index, _)| index)
                    .collect();
                if !faces.contains(&face) {
                    faces.push(face);
                }
            }
        }
    }
    let mut triangles = Vec::new();
    for mut face in faces {
        let center = face
            .iter()
            .map(|index| points[*index].direction)
            .sum::<Vec3>()
            / face.len() as f32;
        let normal = (points[face[1]].direction - points[face[0]].direction)
            .cross(points[face[2]].direction - points[face[0]].direction)
            .normalize_or_zero();
        let first = (points[face[0]].direction - center).normalize_or_zero();
        let second = normal.cross(first);
        face.sort_by(|a, b| {
            let a = points[*a].direction - center;
            let b = points[*b].direction - center;
            a.dot(second)
                .atan2(a.dot(first))
                .total_cmp(&b.dot(second).atan2(b.dot(first)))
        });
        for index in 1..face.len() - 1 {
            let indices = [face[0], face[index], face[index + 1]];
            let matrix = Mat3::from_cols(
                points[indices[0]].direction,
                points[indices[1]].direction,
                points[indices[2]].direction,
            );
            if matrix.determinant().abs() > EPSILON {
                triangles.push(Triangle {
                    points: indices,
                    inverse: matrix.inverse(),
                });
            }
        }
    }
    triangles
}

pub(crate) fn position(speaker: Speaker, has_rears: bool) -> Option<Vec3> {
    use Speaker::*;
    let (azimuth, elevation): (f32, f32) = match speaker {
        FrontLeft => (-30.0, 0.0),
        FrontRight => (30.0, 0.0),
        FrontCenter => (0.0, 0.0),
        LowFrequency => return None,
        BackLeft => (-135.0, 0.0),
        BackRight => (135.0, 0.0),
        FrontLeftOfCenter => (-15.0, 0.0),
        FrontRightOfCenter => (15.0, 0.0),
        BackCenter => (180.0, 0.0),
        SideLeft => (if has_rears { -90.0 } else { -110.0 }, 0.0),
        SideRight => (if has_rears { 90.0 } else { 110.0 }, 0.0),
        TopCenter => (0.0, 90.0),
        TopFrontLeft => (-45.0, 45.0),
        TopFrontCenter => (0.0, 45.0),
        TopFrontRight => (45.0, 45.0),
        TopBackLeft => (-135.0, 45.0),
        TopBackCenter => (180.0, 45.0),
        TopBackRight => (135.0, 45.0),
    };
    let (azimuth, elevation) = (azimuth.to_radians(), elevation.to_radians());
    Some(Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        azimuth.cos() * elevation.cos(),
    ))
}

#[cfg(test)]
#[path = "../tests/spatial/speakers.rs"]
mod tests;
