//! Iso-contour extraction (`Marching Squares`) and 3D convex hull edge extraction
//! for accurate parry-distance falloff shells and convex hull wireframes.

use std::collections::{BTreeMap, BTreeSet};

use glam::{Vec2, Vec3};

/// Extracts linearly interpolated iso-contour segments where `eval(p) == target`
/// across `[min, max]` sampled on an `nx` by `ny` grid.
pub fn marching_squares_2d(
    min: Vec2,
    max: Vec2,
    nx: usize,
    ny: usize,
    target: f32,
    eval: impl Fn(Vec2) -> f32,
) -> Vec<(Vec2, Vec2)> {
    if nx < 2 || ny < 2 {
        return Vec::new();
    }
    let span = max - min;
    if !span.is_finite() || span.x <= 0.0 || span.y <= 0.0 {
        return Vec::new();
    }
    let dx = span.x / (nx as f32 - 1.0);
    let dy = span.y / (ny as f32 - 1.0);

    let mut samples = Vec::with_capacity(nx * ny);
    for iy in 0..ny {
        let y = min.y + dy * iy as f32;
        for ix in 0..nx {
            let x = min.x + dx * ix as f32;
            samples.push(eval(Vec2::new(x, y)) - target);
        }
    }

    let idx = |ix: usize, iy: usize| iy * nx + ix;
    let pos = |ix: usize, iy: usize| Vec2::new(min.x + dx * ix as f32, min.y + dy * iy as f32);

    let mut segments = Vec::new();
    for iy in 0..(ny - 1) {
        for ix in 0..(nx - 1) {
            let c00 = samples[idx(ix, iy)];
            let c10 = samples[idx(ix + 1, iy)];
            let c11 = samples[idx(ix + 1, iy + 1)];
            let c01 = samples[idx(ix, iy + 1)];

            let p00 = pos(ix, iy);
            let p10 = pos(ix + 1, iy);
            let p11 = pos(ix + 1, iy + 1);
            let p01 = pos(ix, iy + 1);

            let mask = ((c00 >= 0.0) as u8)
                | (((c10 >= 0.0) as u8) << 1)
                | (((c11 >= 0.0) as u8) << 2)
                | (((c01 >= 0.0) as u8) << 3);
            if mask == 0 || mask == 15 {
                continue;
            }

            let e0 = interp(p00, p10, c00, c10); // bottom
            let e1 = interp(p10, p11, c10, c11); // right
            let e2 = interp(p01, p11, c01, c11); // top
            let e3 = interp(p00, p01, c00, c01); // left

            match mask {
                1 | 14 => segments.push((e3, e0)),
                2 | 13 => segments.push((e0, e1)),
                3 | 12 => segments.push((e3, e1)),
                4 | 11 => segments.push((e1, e2)),
                5 => {
                    let center = eval((p00 + p11) * 0.5) - target;
                    if center >= 0.0 {
                        segments.push((e3, e2));
                        segments.push((e0, e1));
                    } else {
                        segments.push((e3, e0));
                        segments.push((e1, e2));
                    }
                }
                6 | 9 => segments.push((e0, e2)),
                7 | 8 => segments.push((e2, e3)),
                10 => {
                    let center = eval((p00 + p11) * 0.5) - target;
                    if center >= 0.0 {
                        segments.push((e3, e0));
                        segments.push((e1, e2));
                    } else {
                        segments.push((e3, e2));
                        segments.push((e0, e1));
                    }
                }
                _ => {}
            }
        }
    }
    segments
}

fn interp(a: Vec2, b: Vec2, va: f32, vb: f32) -> Vec2 {
    let denom = va - vb;
    if denom.abs() < 1e-8 {
        (a + b) * 0.5
    } else {
        a + (b - a) * (va / denom).clamp(0.0, 1.0)
    }
}

/// Computes distinct outer convex-hull wireframe edges for a 3D point cloud.
pub fn convex_hull_edges(points: &[Vec3]) -> Vec<(Vec3, Vec3)> {
    let unique = dedup_points(points);
    if unique.len() < 2 {
        return Vec::new();
    }
    if unique.len() == 2 {
        return vec![(unique[0], unique[1])];
    }

    let eps = 1e-4_f32;
    let mut planes: BTreeMap<[i64; 4], Vec3> = BTreeMap::new();
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            for k in (j + 1)..unique.len() {
                let normal = (unique[j] - unique[i]).cross(unique[k] - unique[i]);
                let len = normal.length();
                if len <= 1e-6 {
                    continue;
                }
                let unit = normal / len;
                let mut pos = false;
                let mut neg = false;
                for &p in &unique {
                    let signed = (p - unique[i]).dot(unit);
                    if signed > eps {
                        pos = true;
                    } else if signed < -eps {
                        neg = true;
                    }
                    if pos && neg {
                        break;
                    }
                }
                if pos && neg {
                    continue;
                }
                let outward = if pos { -unit } else { unit };
                let d = outward.dot(unique[i]);
                let key = quantize_plane(outward, d);
                planes.entry(key).or_insert(outward);
            }
        }
    }

    if planes.is_empty() {
        // Coplanar / degenerate hull fallback: perimeter polygon in facet plane.
        return coplanar_perimeter_edges(&unique);
    }

    let mut edges = BTreeSet::new();
    for (&key, &normal) in &planes {
        let d = (key[3] as f32) / 1000.0;
        let on_face: Vec<usize> = unique
            .iter()
            .enumerate()
            .filter_map(|(idx, &p)| ((normal.dot(p) - d).abs() <= 2e-3).then_some(idx))
            .collect();
        if on_face.len() < 2 {
            continue;
        }
        let ordered = order_coplanar_loop(&unique, &on_face, normal);
        for w in 0..ordered.len() {
            let a = ordered[w];
            let b = ordered[(w + 1) % ordered.len()];
            if a != b {
                let edge = if a < b { (a, b) } else { (b, a) };
                edges.insert(edge);
            }
        }
    }

    edges.into_iter().map(|(a, b)| (unique[a], unique[b])).collect()
}

fn dedup_points(points: &[Vec3]) -> Vec<Vec3> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for &p in points {
        if !p.is_finite() {
            continue;
        }
        let key = [
            (p.x * 10_000.0).round() as i64,
            (p.y * 10_000.0).round() as i64,
            (p.z * 10_000.0).round() as i64,
        ];
        if seen.insert(key) {
            out.push(p);
        }
    }
    out
}

fn quantize_plane(n: Vec3, d: f32) -> [i64; 4] {
    [
        (n.x * 1000.0).round() as i64,
        (n.y * 1000.0).round() as i64,
        (n.z * 1000.0).round() as i64,
        (d * 1000.0).round() as i64,
    ]
}

fn order_coplanar_loop(points: &[Vec3], indices: &[usize], normal: Vec3) -> Vec<usize> {
    let centroid = indices.iter().fold(Vec3::ZERO, |acc, &i| acc + points[i]) / indices.len() as f32;
    let tangent = if normal.y.abs() < 0.9 {
        Vec3::Y.cross(normal).normalize()
    } else {
        Vec3::X.cross(normal).normalize()
    };
    let bitangent = normal.cross(tangent).normalize();
    let mut sorted = indices.to_vec();
    sorted.sort_by(|&a, &b| {
        let da = points[a] - centroid;
        let db = points[b] - centroid;
        let aa = da.dot(bitangent).atan2(da.dot(tangent));
        let ab = db.dot(bitangent).atan2(db.dot(tangent));
        aa.total_cmp(&ab)
    });
    sorted
}

fn coplanar_perimeter_edges(unique: &[Vec3]) -> Vec<(Vec3, Vec3)> {
    let mut best_normal = Vec3::Z;
    'outer: for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            for k in (j + 1)..unique.len() {
                let n = (unique[j] - unique[i]).cross(unique[k] - unique[i]);
                if n.length_squared() > 1e-8 {
                    best_normal = n.normalize();
                    break 'outer;
                }
            }
        }
    }
    let all: Vec<usize> = (0..unique.len()).collect();
    let ordered = order_coplanar_loop(unique, &all, best_normal);
    (0..ordered.len())
        .map(|i| (unique[ordered[i]], unique[ordered[(i + 1) % ordered.len()]]))
        .collect()
}
