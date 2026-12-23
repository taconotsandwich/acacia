use glam::Vec3;
use hashbrown::HashSet;

use crate::cloth_data::{BendConstraint, DistanceConstraint};

/// Generate stretch constraints from mesh triangle indices.
///
/// For each unique edge in the triangle mesh, creates a distance constraint
/// with rest_length equal to the distance between the two endpoints.
/// Edges are deduplicated so that shared edges produce only one constraint.
pub fn generate_stretch_constraints(indices: &[u32], positions: &[Vec3]) -> Vec<DistanceConstraint> {
    let mut seen = HashSet::new();
    let mut constraints = Vec::new();

    for tri in indices.as_chunks::<3>().0 {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;

        for &(a, b) in &[(i0, i1), (i1, i2), (i2, i0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            if seen.insert(key) {
                let rest_length = (positions[a] - positions[b]).length();
                constraints.push(DistanceConstraint {
                    p1: a,
                    p2: b,
                    rest_length,
                });
            }
        }
    }

    constraints
}

/// Generate bend constraints from shared-edge triangle pairs.
///
/// For each pair of triangles that share an edge, creates a bend constraint
/// with the four involved vertices and the rest dihedral angle computed from
/// the initial positions. Constraints come in the order their edge first
/// appears in `indices`, so the same mesh always solves in the same order.
pub fn generate_bend_constraints(indices: &[u32], positions: &[Vec3]) -> Vec<BendConstraint> {
    // The vertices opposite each edge (min, max), and the edges in the order
    // they first appear: the map only groups, the list decides the order.
    let mut opposites_of: hashbrown::HashMap<(usize, usize), Vec<usize>> = hashbrown::HashMap::new();
    let mut edges = Vec::new();

    for tri in indices.as_chunks::<3>().0 {
        let verts = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        for i in 0..3 {
            let a = verts[i];
            let b = verts[(i + 1) % 3];
            let opp = verts[(i + 2) % 3];
            let key = if a < b { (a, b) } else { (b, a) };
            opposites_of
                .entry(key)
                .or_insert_with(|| {
                    edges.push(key);
                    Vec::new()
                })
                .push(opp);
        }
    }

    let mut constraints = Vec::new();

    for (e1, e2) in edges {
        let opposites = &opposites_of[&(e1, e2)];
        if opposites.len() == 2 {
            let p3 = opposites[0];
            let p4 = opposites[1];
            let rest_angle = compute_dihedral_angle(positions[e1], positions[e2], positions[p3], positions[p4]);
            constraints.push(BendConstraint {
                p1: e1,
                p2: e2,
                p3,
                p4,
                rest_angle,
            });
        }
    }

    constraints
}

/// Compute the signed dihedral angle between two triangles sharing edge (e1, e2).
///
/// Triangle 1: (e1, e2, p3), Triangle 2: (e1, e2, p4).
/// Returns a signed angle in `[-π, π]` using the shared edge as the reference
/// axis. The sign encodes concavity direction, which bend constraints need to
/// know which way to push.
pub fn compute_dihedral_angle(e1: Vec3, e2: Vec3, p3: Vec3, p4: Vec3) -> f32 {
    measure_dihedral(e1, e2, p3, p4).map_or(0.0, |measurement| measurement.angle)
}

pub(crate) struct DihedralMeasurement {
    pub(crate) angle: f32,
    pub(crate) normal1: Vec3,
    pub(crate) normal2: Vec3,
}

pub(crate) fn measure_dihedral(e1: Vec3, e2: Vec3, p3: Vec3, p4: Vec3) -> Option<DihedralMeasurement> {
    let edge = e2 - e1;
    let n1 = (p3 - e1).cross(edge);
    let n2 = (p4 - e1).cross(edge);

    let n1_len = n1.length();
    let n2_len = n2.length();

    if n1_len < 1e-7 || n2_len < 1e-7 {
        return None;
    }

    let normal1 = n1 / n1_len;
    let normal2 = n2 / n2_len;

    let edge_dir = edge.normalize_or_zero();
    let cos_angle = normal1.dot(normal2).clamp(-1.0, 1.0);
    let sin_angle = normal1.cross(normal2).dot(edge_dir);
    Some(DihedralMeasurement {
        angle: sin_angle.atan2(cos_angle),
        normal1,
        normal2,
    })
}

#[cfg(test)]
#[path = "tests/constraint/mod.rs"]
mod tests;
