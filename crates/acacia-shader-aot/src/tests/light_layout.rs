//! Every engine shader that declares the 3D light record reads the layout
//! `acacia_material::prepare_lights` uploads.

use super::*;

/// `(member name, byte offset)` of `GpuLight3D` v2.
const LIGHT_MEMBERS: &[(&str, u32)] = &[
    ("position_range", 0),
    ("direction_type", 16),
    ("color_intensity", 32),
    ("spot_angles", 48),
    ("shape", 64),
    ("params", 80),
];

fn light_struct_layouts(wgsl: &str) -> Vec<(u32, Vec<(String, u32)>)> {
    let module = naga::front::wgsl::parse_str(wgsl).expect("validated variant parses");
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    module
        .types
        .iter()
        .filter(|(_, ty)| ty.name.as_deref() == Some("GpuLight3D"))
        .map(|(handle, ty)| {
            let naga::TypeInner::Struct { members, .. } = &ty.inner else {
                panic!("GpuLight3D must be a struct");
            };
            let members = members
                .iter()
                .map(|member| (member.name.clone().unwrap_or_default(), member.offset))
                .collect();
            (layouter[handle].size, members)
        })
        .collect()
}

/// Asserts every `GpuLight3D` the named registries declare has the uploaded
/// layout, and returns the `crate/set` names that declare one.
pub(super) fn light_declaring_sets(crate_names: &[&str]) -> BTreeSet<String> {
    let runtime_size = std::mem::size_of::<acacia_material::GpuLight3D>() as u32;
    let expected: Vec<(String, u32)> = LIGHT_MEMBERS
        .iter()
        .map(|(name, offset)| ((*name).to_string(), *offset))
        .collect();
    let mut declaring_sets = BTreeSet::new();

    for (crate_name, sets) in super::corpus::package_registries(crate_names) {
        for set in sets {
            let variants = validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
            for variant in variants {
                for (size, members) in light_struct_layouts(&variant.wgsl) {
                    let label = format!("{crate_name}/{} {:?}", variant.set_name, variant.defines);
                    assert_eq!(size, runtime_size, "{label}: GpuLight3D size");
                    assert_eq!(members, expected, "{label}: GpuLight3D members");
                    declaring_sets.insert(format!("{crate_name}/{}", variant.set_name));
                }
            }
        }
    }
    declaring_sets
}

#[test]
fn material_lit_passes_declare_the_uploaded_light_record() {
    let declaring_sets = light_declaring_sets(&["acacia-material"]);
    for set in [
        "acacia-material/lit_forward",
        "acacia-material/pbr_gbuffer",
        "acacia-material/pbr_deferred_lighting",
        "acacia-material/light_clusters",
        "acacia-material/stylized_forward",
    ] {
        assert!(
            declaring_sets.contains(set),
            "{set} declares GpuLight3D; found {declaring_sets:?}"
        );
    }
}

#[test]
fn volumetric_scatter_declares_the_uploaded_light_record() {
    let declaring_sets = light_declaring_sets(&["acacia-post"]);
    assert!(
        declaring_sets.contains("acacia-post/volumetric_scatter"),
        "acacia-post/volumetric_scatter declares GpuLight3D; found {declaring_sets:?}"
    );
}

#[test]
fn contact_front_and_back_share_one_write_only_image_and_uniform() {
    let variants =
        validate_variant_set(&acacia_material::shader_registry::CONTACT_SHADOWS).unwrap();
    assert_eq!(variants.len(), 1);
    let module = naga::front::wgsl::parse_str(&variants[0].wgsl).unwrap();
    let mut layout = naga::proc::Layouter::default();
    layout.update(module.to_ctx()).unwrap();
    let output = module
        .global_variables
        .iter()
        .find(|(_, g)| {
            g.binding
                .as_ref()
                .is_some_and(|b| b.group == 2 && b.binding == 2)
        })
        .unwrap()
        .1;
    let naga::TypeInner::Image {
        class: naga::ImageClass::Storage { format, access },
        ..
    } = &module.types[output.ty].inner
    else {
        panic!("contact output must be a storage image");
    };
    assert_eq!(*format, naga::StorageFormat::Rg32Uint);
    assert_eq!(*access, naga::StorageAccess::STORE);
    let (ty, _) = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some("ContactParams"))
        .unwrap();
    assert_eq!(layout[ty].size, 160);
    assert_eq!(
        module
            .entry_points
            .iter()
            .filter(|e| e.stage == naga::ShaderStage::Compute)
            .count(),
        1
    );
}

// Numerical projection qualification, not execution of the WGSL marcher.
// Intersections are derived from the authored world plane and camera rays;
// the continuation is independently compared in device depth and world metres.
#[test]
fn contact_receiver_continuation_preserves_projected_planes_and_rejects_steps() {
    use acacia_ecs::GlobalTransform3D;
    use acacia_render3d::{Camera3D, Projection};
    use glam::{DMat4, DVec3};

    for perspective in [false, true] {
        let camera = Camera3D {
            projection: if perspective {
                Projection::Perspective {
                    fov_y: 2.0 * (0.00025_f32 * 33.0 / 2.0).atan(),
                    aspect: 1.0,
                    near: 0.1,
                    far: 10.0,
                }
            } else {
                Projection::Orthographic {
                    left: -0.0165,
                    right: 0.0165,
                    bottom: -0.0165,
                    top: 0.0165,
                    near: 0.1,
                    far: 10.0,
                }
            },
            ..Default::default()
        };
        let matrix = camera.projection_matrix() * camera.view_matrix(&GlobalTransform3D::default());
        let vp = DMat4::from_cols_array(&matrix.to_cols_array().map(f64::from));
        let inverse = vp.inverse();
        let origin = DVec3::new(0.0, 0.0, 3.0);
        let texel = |pixel: f64| 2.0 * (pixel + 0.5) / 33.0 - 1.0;
        let ray = |pixel: f64, z: f64| {
            let a = inverse.project_point3(DVec3::new(texel(pixel), 0.0, 0.0));
            let b = inverse.project_point3(DVec3::new(texel(pixel), 0.0, 1.0));
            a + (b - a) * ((z - a.z) / (b.z - a.z))
        };
        for slope in [1.0, 10.0, 1000.0] {
            let plane_hit = |pixel| {
                let a = ray(pixel, 0.0);
                let b = ray(pixel, 1.0);
                let v = b - a;
                a + v * ((3.0 + slope * a.x - a.z) / (v.z - slope * v.x))
            };
            let one = plane_hit(15.0);
            let two = plane_hit(14.0);
            assert!((vp.project_point3(one).x - texel(15.0)).abs() < 1e-9);
            assert!((vp.project_point3(two).x - texel(14.0)).abs() < 1e-9);
            assert!((two.z - 3.0 - slope * two.x).abs() < 1e-9);
            let predicted_depth = 2.0 * vp.project_point3(one).z - vp.project_point3(origin).z;
            assert!((0.0..=1.0).contains(&predicted_depth));
            let predicted = inverse.project_point3(DVec3::new(texel(14.0), 0.0, predicted_depth));
            assert!(
                (predicted - two).length() < 1e-9,
                "perspective={perspective},slope={slope}"
            );
        }
        let one = ray(15.0, 4.0);
        let actual = ray(14.0, 4.0);
        let legacy = (actual - origin).cross(one - origin).length() / (one - origin).length();
        assert!(legacy < 0.005, "legacy admits a metre step:{legacy}");
        let depth = 2.0 * vp.project_point3(one).z - vp.project_point3(origin).z;
        let predicted = inverse.project_point3(DVec3::new(texel(14.0), 0.0, depth));
        let expected_z = if perspective { 6.0 } else { 5.0 };
        assert!((predicted.z - expected_z).abs() < 1e-9);
        assert!(
            (actual - predicted).length() > 0.99,
            "real world residual rejects the step"
        );
        let bias = 0.005;
        let direction = (ray(14.0, 7.0) - predicted).normalize();
        assert!(((predicted + direction * (bias * 0.99)) - predicted).length() < bias);
        assert!(((predicted + direction * (bias * 1.01)) - predicted).length() > bias);
        eprintln!(
            "contact projection perspective={perspective}:legacy={legacy},step_residual={},valid slopes=1/10/1000",
            (actual - predicted).length()
        );
    }
}
