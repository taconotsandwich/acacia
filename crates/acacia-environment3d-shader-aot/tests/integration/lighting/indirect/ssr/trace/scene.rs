use acacia_mesh::primitives::cube_mesh;
use glam::{DMat4, DQuat, DVec3, Vec3};

#[derive(Clone, Copy, Debug)]
pub(super) enum Case {
    OriginOnly,
    Original64,
    UnderResolved32,
    FrontOnly,
    BehindHit,
    Occluded,
    NearSibling,
}

pub(super) const CASES: [Case; 7] = [
    Case::OriginOnly,
    Case::Original64,
    Case::UnderResolved32,
    Case::FrontOnly,
    Case::BehindHit,
    Case::Occluded,
    Case::NearSibling,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    Receiver,
    Blue,
    Green,
    NearRed,
}

struct Triangle {
    vertices: [DVec3; 3],
    owner: Owner,
}

#[derive(Clone, Copy)]
struct Hit {
    distance: f64,
    point: DVec3,
    normal: DVec3,
    owner: Owner,
}

pub(super) struct Samples {
    pub size: u32,
    pub depth: Vec<f32>,
    pub normals: Vec<[f32; 4]>,
    pub radiance: Vec<[f32; 4]>,
    pub max_distance: f32,
    pub expected: Option<Vec3>,
}

const EYE: DVec3 = DVec3::new(0.0, 0.0, 3.0);

fn append_cube(
    output: &mut Vec<Triangle>,
    owner: Owner,
    position: DVec3,
    scale: DVec3,
    rotation: DQuat,
) {
    let mesh = cube_mesh();
    assert_eq!((mesh.positions.len(), mesh.indices.len()), (24, 36));
    let transform = DMat4::from_scale_rotation_translation(scale, rotation, position);
    let vertices: Vec<_> = mesh
        .positions
        .iter()
        .map(|p| transform.transform_point3(Vec3::from_array(*p).as_dvec3()))
        .collect();
    output.extend(
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|indices| Triangle {
                vertices: std::array::from_fn(|i| vertices[indices[i] as usize]),
                owner,
            }),
    );
}

// Independent triangle intersections supply camera-visible depth and ownership.
// This reference does not implement either screen-space traversal.
fn nearest(triangles: &[Triangle], origin: DVec3, direction: DVec3) -> Option<Hit> {
    triangles
        .iter()
        .filter_map(|triangle| {
            let [a, b, c] = triangle.vertices;
            let e1 = b - a;
            let e2 = c - a;
            let p = direction.cross(e2);
            let determinant = e1.dot(p);
            if determinant.abs() < 1e-12 {
                return None;
            }
            let inverse = determinant.recip();
            let offset = origin - a;
            let u = offset.dot(p) * inverse;
            let q = offset.cross(e1);
            let v = direction.dot(q) * inverse;
            let distance = e2.dot(q) * inverse;
            if u < 0.0 || v < 0.0 || u + v > 1.0 || distance <= 1e-8 {
                return None;
            }
            Some(Hit {
                distance,
                point: origin + direction * distance,
                normal: e1.cross(e2).normalize(),
                owner: triangle.owner,
            })
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

fn camera_ray(x: f64, y: f64, size: u32) -> DVec3 {
    DVec3::new(x / f64::from(size) - 0.5, 0.5 - y / f64::from(size), -1.0).normalize()
}

fn project(point: DVec3) -> [f64; 2] {
    let depth = EYE.z - point.z;
    [0.5 + point.x / depth, 0.5 - point.y / depth]
}

fn radiance(owner: Owner) -> [f32; 4] {
    match owner {
        Owner::Receiver => [4.0, 0.0, 0.0, 1.0],
        Owner::Blue => [0.0, 0.0, 8.0, 1.0],
        Owner::Green => [0.0, 8.0, 0.0, 1.0],
        Owner::NearRed => [8.0, 0.0, 0.0, 1.0],
    }
}

impl Samples {
    pub fn new(case: Case) -> Self {
        let size = if matches!(case, Case::UnderResolved32) {
            32
        } else {
            64
        };
        let rotation = DQuat::from_rotation_y(55_f64.to_radians());
        let mut triangles = Vec::new();
        append_cube(
            &mut triangles,
            Owner::Receiver,
            rotation * DVec3::new(0.0, 0.0, -0.5),
            DVec3::new(40.0, 40.0, 1.0),
            rotation,
        );
        match case {
            Case::OriginOnly => {}
            Case::FrontOnly | Case::BehindHit => append_cube(
                &mut triangles,
                Owner::Blue,
                DVec3::new(0.75, 0.0, -0.31),
                DVec3::new(0.8, 3.0, 0.02),
                DQuat::IDENTITY,
            ),
            Case::Occluded => {
                append_cube(
                    &mut triangles,
                    Owner::Blue,
                    DVec3::new(1.25, 0.0, -0.51),
                    DVec3::new(0.5, 3.0, 0.02),
                    DQuat::IDENTITY,
                );
                append_cube(
                    &mut triangles,
                    Owner::Green,
                    DVec3::new(0.975, 0.0, -0.21),
                    DVec3::new(1.25, 3.0, 0.02),
                    DQuat::IDENTITY,
                );
            }
            Case::Original64 | Case::UnderResolved32 | Case::NearSibling => append_cube(
                &mut triangles,
                Owner::Blue,
                DVec3::new(1.15, 0.0, -0.44),
                DVec3::new(0.12, 3.0, 1.4),
                DQuat::IDENTITY,
            ),
        }
        if matches!(case, Case::NearSibling) {
            append_cube(
                &mut triangles,
                Owner::NearRed,
                DVec3::new(48.5 / 64.0 - 0.5, 0.5 - 47.5 / 64.0, 2.0),
                DVec3::splat(0.01),
                DQuat::IDENTITY,
            );
        }
        let center = f64::from(size) * 0.5 + 0.5;
        let incident = camera_ray(center, center, size);
        let origin = nearest(&triangles, EYE, incident).unwrap();
        assert_eq!(
            origin.owner,
            Owner::Receiver,
            "{case:?}: receiver must own centre"
        );
        let reflected = incident - 2.0 * origin.normal.dot(incident) * origin.normal;
        let first = nearest(&triangles, origin.point, reflected);
        let max_distance = match case {
            Case::FrontOnly => 0.6,
            Case::BehindHit => 1.0,
            _ => 20.0,
        };
        if matches!(case, Case::OriginOnly) {
            assert!(first.is_none());
        } else {
            let hit = first.unwrap();
            assert_eq!(
                hit.owner,
                if matches!(case, Case::Occluded) {
                    Owner::Green
                } else {
                    Owner::Blue
                }
            );
            assert_eq!(
                hit.distance < f64::from(max_distance),
                !matches!(case, Case::FrontOnly)
            );
            let uv = project(hit.point);
            assert!(uv.iter().all(|v| *v > 0.0 && *v < 1.0));
        }

        let mut depth = Vec::new();
        let mut normals = Vec::new();
        let mut colors = Vec::new();
        let mut hits = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let hit = nearest(
                    &triangles,
                    EYE,
                    camera_ray(f64::from(x) + 0.5, f64::from(y) + 0.5, size),
                )
                .unwrap();
                let distance = EYE.z - hit.point.z;
                let value = 50.0 / 49.9 - 5.0 / (49.9 * distance);
                assert!(value > 0.0 && value < 1.0);
                depth.push(value as f32);
                normals.push(hit.normal.as_vec3().extend(0.0).to_array());
                colors.push(radiance(hit.owner));
                hits.push(hit);
            }
        }
        let blue = hits.iter().filter(|hit| hit.owner == Owner::Blue).count();
        let parameter_at_u = |u: f64| {
            let a = u - 0.5;
            (a * (EYE.z - origin.point.z) - origin.point.x) / (reflected.x + a * reflected.z)
        };
        if matches!(case, Case::Occluded) {
            assert_eq!(blue, 0, "the visible occluder must hide the blue card");
            assert!(hits.iter().filter(|hit| hit.owner == Owner::Green).count() >= 8);
        } else if !matches!(case, Case::OriginOnly) {
            assert!(blue >= 8, "{case:?}: actual source field must contain blue");
        }
        if matches!(case, Case::NearSibling) {
            assert_eq!(hits[(47 * size + 48) as usize].owner, Owner::NearRed);
            let target_uv = project(first.unwrap().point);
            let target_pixel = [
                (target_uv[0] * f64::from(size)).floor() as u32,
                (target_uv[1] * f64::from(size)).floor() as u32,
            ];
            assert_eq!([target_pixel[0] / 16, target_pixel[1] / 16], [3, 2]);

            // Independent whole-cell geometry proves the four empty prefix
            // intervals. The canonical walk must therefore ascend through
            // mip0/1/2/3 into mip4's [48,64)x[32,48) tile, which contains both
            // the off-ray near sample and the on-ray blue intersection.
            for (mip, left, right) in [(0, 33, 34), (1, 34, 36), (2, 36, 40), (3, 40, 48)] {
                let width = 1_u32 << mip;
                let entry = parameter_at_u(f64::from(left) / f64::from(size));
                let exit = parameter_at_u(f64::from(right) / f64::from(size));
                let uv = project(origin.point + reflected * entry);
                let row =
                    ((uv[1] * f64::from(size) + 0.5) / f64::from(width)).floor() as u32 * width;
                let mut nearest_z = f64::NEG_INFINITY;
                for y in row..row + width {
                    for x in left..right {
                        let hit = hits[(y * size + x) as usize];
                        assert_eq!(hit.owner, Owner::Receiver);
                        nearest_z = nearest_z.max(hit.point.z);
                    }
                }
                let farthest_ray_z =
                    (origin.point.z + reflected.z * entry).min(origin.point.z + reflected.z * exit);
                assert!(
                    farthest_ray_z > nearest_z,
                    "each prefix interval must be wholly in front of its nearest surface"
                );
            }
            let tile_entry = parameter_at_u(48.0 / f64::from(size));
            let tile_exit = parameter_at_u(64.0 / f64::from(size));
            assert!(tile_entry > 0.0 && tile_exit < f64::from(max_distance));
            for t in [tile_entry, tile_exit] {
                let y = project(origin.point + reflected * t)[1] * f64::from(size);
                assert!(
                    (32.0..34.0).contains(&y),
                    "ray must stay away from red pixel row47"
                );
            }
            let near = hits[(47 * size + 48) as usize];
            assert!(
                near.point.z > origin.point.z && reflected.z < 0.0,
                "the near object is behind the departing reflected ray"
            );
            assert!(
                origin.point.z + reflected.z * tile_entry < near.point.z - 0.1,
                "the coarse tile must not skip all siblings merely because its nearest sample is in front"
            );
        }
        if matches!(case, Case::FrontOnly) {
            let end = origin.point + reflected * f64::from(max_distance);
            let uv = project(end);
            let pixel = (uv[1] * f64::from(size)).floor() as u32 * size
                + (uv[0] * f64::from(size)).floor() as u32;
            let surface = hits[pixel as usize];
            assert_eq!(surface.owner, Owner::Blue);
            assert!(end.z - surface.point.z > 0.0 && end.z - surface.point.z < 0.1);
        }
        if matches!(case, Case::UnderResolved32) {
            let mut blue_cells = 0;
            let mut front_cells = 0;
            let mut behind_cells = 0;
            for x in 0..size {
                let enter = parameter_at_u(f64::from(x) / f64::from(size));
                let exit = parameter_at_u(f64::from(x + 1) / f64::from(size));
                if enter <= 0.0 || exit <= enter || enter >= f64::from(max_distance) {
                    continue;
                }
                let uv = project(origin.point + reflected * ((enter + exit) * 0.5));
                let y = (uv[1] * f64::from(size)).floor() as u32;
                if y >= size {
                    continue;
                }
                let surface = hits[(y * size + x) as usize];
                if surface.owner == Owner::Blue {
                    blue_cells += 1;
                    let ray_enter_z = origin.point.z + reflected.z * enter;
                    let ray_exit_z = origin.point.z + reflected.z * exit;
                    let wholly_front = ray_enter_z.min(ray_exit_z) >= surface.point.z;
                    let wholly_behind = ray_enter_z.max(ray_exit_z) < surface.point.z - 0.1;
                    assert!(
                        wholly_front || wholly_behind,
                        "the visible blue interval must not overlap the finite behind-surface shell"
                    );
                    front_cells += usize::from(wholly_front);
                    behind_cells += usize::from(wholly_behind);
                }
            }
            assert!(
                blue_cells > 0,
                "finite-slab rejection must cover real visible blue cells"
            );
            assert!(front_cells > 0 && behind_cells > 0);
        }
        let expected = match case {
            Case::OriginOnly | Case::FrontOnly | Case::UnderResolved32 => None,
            Case::Occluded => Some(Vec3::Y * 8.0),
            _ => Some(Vec3::Z * 8.0),
        };
        Self {
            size,
            depth,
            normals,
            radiance: colors,
            max_distance,
            expected,
        }
    }
}
