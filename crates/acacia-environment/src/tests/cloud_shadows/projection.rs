use super::*;

fn points(min: Vec3, max: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ]
}

#[test]
fn every_distinct_field_fits_one_bounded_volume_without_dropping_fields() {
    for (fields, samples, side) in [
        (1, 64, 64),
        (2, 64, 128),
        (9, 32, 96),
        (64, 32, 128),
        (65, 16, 80),
        (262144, 2, 128),
    ] {
        let packing = Packing::new(fields).unwrap();
        assert_eq!((packing.samples, packing.side), (samples, side));
        assert!(u64::from(side).pow(3) * 4 <= 8 * 1024 * 1024);
        let last = packing.origin(fields - 1);
        assert!(last.iter().all(|at| *at + samples <= side));
    }
    assert!(Packing::new(0).is_err());
    assert!(Packing::new(262145).is_err());
}

#[test]
fn snapped_supported_cell_centres_cover_actual_receiver_bounds_even_at_minimum_resolution() {
    for fields in [1, 2, 9, 262144] {
        let packing = Packing::new(fields).unwrap();
        for centre in [
            Vec3::ZERO,
            Vec3::new(12345.0, -7.25, 6789.0),
            Vec3::new(-50000.0, 4000.0, 30000.0),
        ] {
            let raw = points(
                centre - Vec3::new(31.0, 0.1, 5.0),
                centre + Vec3::new(27.0, 50.0, 9.0),
            );
            let bounds = Bounds::new(&raw).unwrap();
            let meta = bounds.metadata(packing, 0).unwrap();
            let min = Vec3::from_array(meta.world_min[..3].try_into().unwrap());
            let scale = Vec3::from_array(meta.world_scale[..3].try_into().unwrap());
            for point in raw {
                let cell = (point - min) * scale * packing.samples as f32 - 0.5;
                assert!(
                    cell.cmpge(Vec3::ZERO).all()
                        && cell.cmple(Vec3::splat(packing.samples as f32 - 1.0)).all(),
                    "unsupported receiver {cell:?} at {} samples",
                    packing.samples
                );
            }
        }
    }
}

#[test]
fn nonfinite_receivers_are_rejected_before_grid_coordinate_conversion() {
    let mut raw = points(Vec3::ZERO, Vec3::ONE);
    raw[3].x = f32::NAN;
    assert!(Bounds::new(&raw).is_err());
    raw[3].x = f32::INFINITY;
    assert!(Bounds::new(&raw).is_err());
}
