use super::*;

fn apply<const N: usize>(matrix: &ChannelMixMatrix, input: &[f32]) -> [f32; N] {
    let mut output = [0.0; N];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        matrix.process(input, &mut output).unwrap()
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    output
}

fn close(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }
}

#[test]
fn first_order_encoders_and_fuma_conversion_follow_known_basis_vectors() {
    for (direction, ambix, fuma) in [
        (
            Vec3::X,
            [1.0, 0.0, 0.0, 1.0],
            [std::f32::consts::FRAC_1_SQRT_2, 1.0, 0.0, 0.0],
        ),
        (
            Vec3::Y,
            [1.0, 1.0, 0.0, 0.0],
            [std::f32::consts::FRAC_1_SQRT_2, 0.0, 1.0, 0.0],
        ),
        (
            -Vec3::Z,
            [1.0, 0.0, -1.0, 0.0],
            [std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, -1.0],
        ),
    ] {
        close(
            &apply::<4>(
                &AmbisonicFormat::Ambix
                    .encoding_matrix(direction * 13.0)
                    .unwrap(),
                &[1.0],
            ),
            &ambix,
        );
        close(
            &apply::<4>(
                &AmbisonicFormat::Fuma.encoding_matrix(direction).unwrap(),
                &[1.0],
            ),
            &fuma,
        );
        close(
            &apply::<4>(
                &AmbisonicFormat::Fuma.conversion_matrix(AmbisonicFormat::Ambix),
                &fuma,
            ),
            &ambix,
        );
        close(
            &apply::<4>(
                &AmbisonicFormat::Ambix.conversion_matrix(AmbisonicFormat::Fuma),
                &ambix,
            ),
            &fuma,
        );
    }
    close(
        &apply::<4>(
            &AmbisonicFormat::Fuma.conversion_matrix(AmbisonicFormat::Ambix),
            &[2.0, 3.0, 5.0, 7.0],
        ),
        &[2.0 * std::f32::consts::SQRT_2, 5.0, 7.0, 3.0],
    );
}

#[test]
fn soundfield_rotation_preserves_omni_and_rotates_directional_energy() {
    let yaw = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let arbitrary = Quat::from_euler(glam::EulerRot::ZYX, 0.72, -0.31, 0.43);
    for format in [AmbisonicFormat::Ambix, AmbisonicFormat::Fuma] {
        let front = apply::<4>(&format.encoding_matrix(Vec3::X).unwrap(), &[0.75]);
        let left = apply::<4>(&format.encoding_matrix(Vec3::Y).unwrap(), &[0.75]);
        close(
            &apply::<4>(&format.rotation_matrix(yaw).unwrap(), &front),
            &left,
        );
        let original = [0.3, -0.2, 0.7, 0.11];
        let turned = apply::<4>(&format.rotation_matrix(arbitrary).unwrap(), &original);
        assert_eq!(turned[0], original[0]);
        let power = |samples: &[f32]| {
            samples[1..]
                .iter()
                .map(|sample| sample * sample)
                .sum::<f32>()
        };
        assert!((power(&turned) - power(&original)).abs() < 1e-6);
        close(
            &apply::<4>(
                &format.rotation_matrix(arbitrary.conjugate()).unwrap(),
                &turned,
            ),
            &original,
        );
        let scaled = Quat::from_xyzw(yaw.x * 3.0, yaw.y * 3.0, yaw.z * 3.0, yaw.w * 3.0);
        close(
            &apply::<4>(&format.rotation_matrix(scaled).unwrap(), &front),
            &left,
        );
    }
}

#[test]
fn ambisonic_decoding_preserves_stereo_order_and_silent_lfe() {
    let swapped = SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap();
    for format in [AmbisonicFormat::Ambix, AmbisonicFormat::Fuma] {
        let left = apply::<4>(&format.encoding_matrix(Vec3::Y).unwrap(), &[1.0]);
        close(
            &apply::<2>(
                &format.decoding_matrix(&SpeakerLayout::stereo()).unwrap(),
                &left,
            ),
            &[1.0, 0.0],
        );
        close(
            &apply::<2>(&format.decoding_matrix(&swapped).unwrap(), &left),
            &[0.0, 1.0],
        );
        close(
            &apply::<1>(
                &format.decoding_matrix(&SpeakerLayout::mono()).unwrap(),
                &left,
            ),
            &[1.0],
        );
        let omni = format.encode_frame(1.0, Vec3::ZERO);
        let surround = apply::<12>(
            &format
                .decoding_matrix(&SpeakerLayout::surround_7_1_4())
                .unwrap(),
            &omni,
        );
        assert_eq!(surround[3], 0.0);
        for (index, sample) in surround.into_iter().enumerate() {
            if index != 3 {
                assert!((sample - 1.0 / 11.0).abs() < 1e-6);
            }
        }
        let output = SpeakerLayout::new(vec![Speaker::FrontCenter, Speaker::BackCenter]).unwrap();
        let front = apply::<4>(&format.encoding_matrix(Vec3::X).unwrap(), &[1.0]);
        close(
            &apply::<2>(&format.decoding_matrix(&output).unwrap(), &front),
            &[1.0, 0.0],
        );
    }
}

#[test]
fn ambisonic_matrix_construction_rejects_invalid_directions_rotations_and_layouts() {
    let format = AmbisonicFormat::Ambix;
    for direction in [
        Vec3::ZERO,
        Vec3::splat(f32::NAN),
        Vec3::splat(f32::INFINITY),
    ] {
        assert!(format.encoding_matrix(direction).is_err());
    }
    for rotation in [
        Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
    ] {
        assert!(format.rotation_matrix(rotation).is_err());
    }
    assert!(
        format
            .decoding_matrix(&SpeakerLayout::discrete(4).unwrap())
            .is_err()
    );
    assert!(
        format
            .decoding_matrix(&SpeakerLayout::new(vec![Speaker::LowFrequency]).unwrap())
            .is_err()
    );
    assert!(AmbisonicFormat::from_id(2).is_err());
    assert!(
        format
            .encoding_matrix(Vec3::splat(f32::MAX))
            .unwrap()
            .gains()
            .iter()
            .all(|value| value.is_finite())
    );
}
