use glam::Vec3;
use hashbrown::HashSet;

use crate::cloth_data::{BendConstraint, DistanceConstraint};

/// Generate stretch constraints from mesh triangle indices.
///
/// For each unique edge in the triangle mesh, creates a distance constraint
/// with rest_length equal to the distance between the two endpoints.
/// Edges are deduplicated so that shared edges produce only one constraint.
pub fn generate_stretch_constraints(
    indices: &[u32],
    positions: &[Vec3],
) -> Vec<DistanceConstraint> {
    let mut seen = HashSet::new();
    let mut constraints = Vec::new();

    for tri in indices.chunks_exact(3) {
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
/// the initial positions.
pub fn generate_bend_constraints(indices: &[u32], positions: &[Vec3]) -> Vec<BendConstraint> {
    // Map each edge (min, max) to a list of (opposite_vertex, triangle_index)
    let mut edge_map: hashbrown::HashMap<(usize, usize), Vec<usize>> = hashbrown::HashMap::new();

    for (tri_idx, tri) in indices.chunks_exact(3).enumerate() {
        let verts = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        // For each edge of the triangle, record the opposite vertex
        for i in 0..3 {
            let a = verts[i];
            let b = verts[(i + 1) % 3];
            let opp = verts[(i + 2) % 3];
            let key = if a < b { (a, b) } else { (b, a) };
            let _ = tri_idx;
            edge_map.entry(key).or_default().push(opp);
        }
    }

    let mut constraints = Vec::new();

    for (&(e1, e2), opposites) in &edge_map {
        if opposites.len() == 2 {
            let p3 = opposites[0];
            let p4 = opposites[1];
            let rest_angle =
                compute_dihedral_angle(positions[e1], positions[e2], positions[p3], positions[p4]);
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

pub(crate) fn measure_dihedral(
    e1: Vec3,
    e2: Vec3,
    p3: Vec3,
    p4: Vec3,
) -> Option<DihedralMeasurement> {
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
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn stretch_constraints_from_single_triangle() {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2];

        let constraints = generate_stretch_constraints(&indices, &positions);
        assert_eq!(constraints.len(), 3);

        // Check rest lengths
        for c in &constraints {
            let expected = (positions[c.p1] - positions[c.p2]).length();
            assert!((c.rest_length - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn stretch_constraints_deduplicate_shared_edges() {
        // Two triangles sharing edge (1, 2):
        //   Triangle 0: (0, 1, 2)
        //   Triangle 1: (1, 3, 2)
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 0.0),
            Vec3::new(1.5, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2, 1, 3, 2];

        let constraints = generate_stretch_constraints(&indices, &positions);
        // 3 edges from first tri + 2 new edges from second tri (edge 1-2 shared) = 5
        assert_eq!(constraints.len(), 5);

        // Verify no duplicate edges
        let mut edge_set = HashSet::new();
        for c in &constraints {
            let key = if c.p1 < c.p2 {
                (c.p1, c.p2)
            } else {
                (c.p2, c.p1)
            };
            assert!(edge_set.insert(key), "duplicate edge: {:?}", key);
        }
    }

    #[test]
    fn bend_constraints_from_shared_edge() {
        // Two coplanar triangles sharing edge (1, 2)
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 0.0),
            Vec3::new(1.5, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2, 1, 3, 2];

        let constraints = generate_bend_constraints(&indices, &positions);
        assert_eq!(constraints.len(), 1);

        let c = &constraints[0];
        // Shared edge should be (1, 2), opposites 0 and 3
        let edge = if c.p1 < c.p2 {
            (c.p1, c.p2)
        } else {
            (c.p2, c.p1)
        };
        assert_eq!(edge, (1, 2));
        let mut opp = [c.p3, c.p4];
        opp.sort();
        assert_eq!(opp, [0, 3]);
    }

    #[test]
    fn bend_constraint_rest_angle_for_coplanar_triangles_is_signed_pi() {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 0.0),
            Vec3::new(1.5, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2, 1, 3, 2];

        let constraints = generate_bend_constraints(&indices, &positions);
        assert_eq!(constraints.len(), 1);
        assert!(
            (constraints[0].rest_angle.abs() - std::f32::consts::PI).abs() < 1e-6,
            "expected the signed coplanar angle to be +pi or -pi, got {}",
            constraints[0].rest_angle
        );
    }

    #[test]
    fn bend_constraint_rest_angle_right_angle() {
        // Two triangles at ~90 degrees
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, 0.0, 1.0), // in XZ plane
            Vec3::new(0.5, 1.0, 0.0), // in XY plane
        ];
        let indices = vec![0, 1, 2, 0, 1, 3];

        let constraints = generate_bend_constraints(&indices, &positions);
        assert_eq!(constraints.len(), 1);
        let angle = constraints[0].rest_angle;
        // Should be approximately pi/2 (90 degrees); sign depends on winding
        assert!(
            (angle.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.2,
            "expected ~pi/2, got {}",
            angle
        );
    }

    #[test]
    fn no_bend_constraints_for_single_triangle() {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2];

        let constraints = generate_bend_constraints(&indices, &positions);
        assert_eq!(constraints.len(), 0);
    }

    #[test]
    fn quad_mesh_constraints() {
        // A quad: two triangles sharing the diagonal
        //  0---1
        //  |  /|
        //  | / |
        //  |/  |
        //  2---3
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),  // 0: top-left
            Vec3::new(1.0, 0.0, 0.0),  // 1: top-right
            Vec3::new(0.0, -1.0, 0.0), // 2: bottom-left
            Vec3::new(1.0, -1.0, 0.0), // 3: bottom-right
        ];
        let indices = vec![
            0, 1, 2, // upper-left triangle
            1, 3, 2, // lower-right triangle
        ];

        let stretch = generate_stretch_constraints(&indices, &positions);
        let bend = generate_bend_constraints(&indices, &positions);

        // 4 outer edges + 1 diagonal = 5 stretch constraints
        assert_eq!(stretch.len(), 5);
        // 1 shared diagonal edge = 1 bend constraint
        assert_eq!(bend.len(), 1);
    }
}
