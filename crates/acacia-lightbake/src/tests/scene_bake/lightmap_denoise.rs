use super::*;

fn fixture(width: usize, height: usize) -> (Vec<Option<SurfaceTexel>>, Vec<ProbeVolumeSample>) {
    let mut surface = Vec::new();
    let mut values = Vec::new();
    for y in 0..height {
        for x in 0..width {
            surface.push(Some(SurfaceTexel {
                position: Vec3::new(x as f32, y as f32, 0.0),
                normal: Vec3::Z,
            }));
            values.push(ProbeVolumeSample {
                l0: Vec3::ONE,
                l1: [Vec3::splat(0.2), Vec3::splat(-0.1), Vec3::splat(0.5)],
                validity: 1.0,
                ..Default::default()
            });
        }
    }
    (surface, values)
}

#[test]
fn denoising_reduces_noise_and_preserves_directional_ratios_and_coverage() {
    let (mut surface, mut values) = fixture(9, 9);
    for (i, value) in values.iter_mut().enumerate() {
        let scale = if i % 2 == 0 { 1.2 } else { 0.8 };
        value.l0 *= scale;
        value.l1 = value.l1.map(|coefficient| coefficient * scale);
    }
    surface[0] = None;
    values[0] = ProbeVolumeSample::default();
    let error = |values: &[ProbeVolumeSample]| {
        values[1..]
            .iter()
            .map(|v| (v.l0.x - 1.0).powi(2))
            .sum::<f32>()
            / 80.0
    };
    let before = error(&values);
    denoise([9, 9], &surface, &mut values);
    assert!(
        error(&values) < before * 0.15,
        "{} -> {}",
        before,
        error(&values)
    );
    assert_eq!(values[0], ProbeVolumeSample::default());
    for value in &values[1..] {
        assert_eq!(value.validity, 1.0);
        assert!((value.l1[0] - value.l0 * 0.2).length() < 1e-6);
        assert!((value.l1[1] + value.l0 * 0.1).length() < 1e-6);
        assert!((value.l1[2] - value.l0 * 0.5).length() < 1e-6);
    }
}

#[test]
fn denoising_preserves_constant_values_and_stops_at_geometry_and_light_edges() {
    let (surface, mut values) = fixture(8, 4);
    let expected = values.clone();
    denoise([8, 4], &surface, &mut values);
    for (a, b) in values.iter().zip(expected) {
        assert!(a.l0.distance(b.l0) < 1e-6);
        assert!(a.l1[2].distance(b.l1[2]) < 1e-6);
    }
    for boundary in 0..3 {
        let (mut surface, mut values) = fixture(8, 4);
        for y in 0..4 {
            for x in 4..8 {
                let index = y * 8 + x;
                values[index].l0 = Vec3::splat(if boundary == 2 { 100.0 } else { 2.0 });
                if boundary == 0 {
                    surface[index].as_mut().unwrap().normal = Vec3::Y;
                }
                if boundary == 1 {
                    surface[index].as_mut().unwrap().position.z = 100.0;
                }
            }
        }
        let expected = values.clone();
        denoise([8, 4], &surface, &mut values);
        for (a, b) in values.iter().zip(expected) {
            assert!(
                a.l0.distance(b.l0) < 0.1,
                "boundary {boundary}: {a:?} {b:?}"
            );
        }
    }
}
