//! Every engine shader that declares the 3D light record reads the layout
//! `acacia_material::prepare_lights` uploads.

use acacia_shader::validate_variant_set;
use acacia_shader_test_support::light_layout::{LIGHT_RECORD_SIZE, light_declaring_sets};

#[test]
fn material_lit_passes_declare_the_uploaded_light_record() {
    assert_eq!(
        std::mem::size_of::<acacia_material::GpuLight3D>() as u32,
        LIGHT_RECORD_SIZE
    );
    let declaring_sets =
        light_declaring_sets(&super::corpus::package_registries(&["acacia-material"]));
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
