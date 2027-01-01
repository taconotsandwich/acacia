use acacia_curve::{CurveInterpolation};
// A cubic-spline rotation channel with two keys: identity at t=0 and a
// 90-degree yaw at t=1. In/out tangents are zero. Layout per key is
// [in-tangent, value, out-tangent].
fn cubic_rotation() -> RawQuat {
    RawQuat {
        times: vec![0.0, 1.0],
        values: vec![
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
            [0.0, 0.0, 0.0, 0.0],
        ],
        interp: Interp::Cubic,
    }
}

#[test]
fn cubic_spline_resamples_to_dense_linear_keys() {
    let accum = BoneAccum {
        rotation: Some(cubic_rotation()),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert!(
        track.rotations.len() >= 10,
        "expected a dense resample, got {} keys",
        track.rotations.len()
    );
    let first = track.rotations.first().unwrap().value;
    let last = track.rotations.last().unwrap().value;
    assert!((first.w - 1.0).abs() < 1e-3, "first key should be identity");
    assert!(
        (last.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3,
        "last key should reach the 90-degree yaw"
    );
}

#[test]
fn cubic_spline_keyframes_mode_keeps_value_keys() {
    let accum = BoneAccum {
        rotation: Some(cubic_rotation()),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Keyframes);

    // Native keyframe count is preserved; tangents are dropped and the
    // interpolation collapses to linear.
    assert_eq!(track.rotations.len(), 2);
    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert!((track.rotations[0].value.w - 1.0).abs() < 1e-3);
    assert!((track.rotations[1].value.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
}

#[test]
fn linear_rotation_passes_through_natively() {
    let accum = BoneAccum {
        rotation: Some(RawQuat {
            times: vec![0.0, 1.0],
            values: vec![
                [0.0, 0.0, 0.0, 1.0],
                [
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
            ],
            interp: Interp::Linear,
        }),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert_eq!(track.rotations.len(), 2);
}

fn push_f32s(bin: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        bin.extend_from_slice(&value.to_le_bytes());
    }
}

fn assert_quat_close(actual: glam::Quat, expected: [f32; 4], label: &str) {
    let got = actual.to_array();
    for (idx, (a, e)) in got.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() < 1e-5,
            "{label} component {idx}: expected {expected:?}, got {got:?}"
        );
    }
}

#[test]
fn cubic_spline_rotation_matches_gltf_hermite_formula() {
    let times = [0.0f32, 2.0, 4.0];
    let values: [[f32; 4]; 9] = [
        // k = 0: in, value, out
        [0.1, -0.2, 0.3, 0.4],
        [0.2, 0.4, 0.4, 0.8],
        [0.3, -0.5, 0.7, 0.2],
        // k = 1: in, value, out
        [-0.4, 0.6, -0.2, 0.5],
        [0.2, -0.4, 0.8, 0.4],
        [-0.7, 0.3, 0.5, -0.4],
        // k = 2: in, value, out
        [0.6, -0.1, 0.4, -0.3],
        [-0.4, 0.2, 0.4, 0.8],
        [0.2, 0.8, -0.3, 0.1],
    ];
    let mut bin = Vec::new();
    push_f32s(&mut bin, &times);
    let values_off = bin.len();
    for q in &values {
        push_f32s(&mut bin, q);
    }
    let values_bytes = values.len() * 16;
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [{{"name": "Bone"}}],
            "animations": [{{
                "samplers": [{{"input": 0, "output": 1, "interpolation": "CUBICSPLINE"}}],
                "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "rotation"}}}}]
            }}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "type": "SCALAR", "count": 3, "min": [0.0], "max": [4.0]}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC4", "count": 9}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 12}},
                {{"buffer": 0, "byteOffset": {values_off}, "byteLength": {values_bytes}}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);

    let settings = ModelImportSettings {
        animation_sample_rate: 4.0,
        cubic_spline: CubicSplineMode::Resample,
        ..Default::default()
    };
    let model = build_document(&doc, &buffers, &[], &resolved(settings)).unwrap();

    let track = &model.animations[0].bone_tracks[0];
    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert_eq!(track.rotations.len(), 17);

    assert_eq!(track.rotations[0].time, 0.0);
    assert_quat_close(track.rotations[0].value.to_glam(), [0.2, 0.4, 0.4, 0.8], "t=0.0");

    // s = 0.25 on [0.0, 2.0] (dt = 2.0): h00 = 27/32, h10*dt = 9/32, h01 = 5/32, h11*dt = -3/32.
    assert_eq!(track.rotations[2].time, 0.5);
    assert_quat_close(
        track.rotations[2].value.to_glam(),
        [0.303_145_8, 0.073_579_07, 0.638_666_4, 0.703_416],
        "t=0.5",
    );

    // s = 0.25 on [2.0, 4.0] (dt = 2.0): pins segment 1 and cubic_out_quat(values, 1).
    assert_eq!(track.rotations[10].time, 2.5);
    assert_quat_close(
        track.rotations[10].value.to_glam(),
        [-0.153_431_82, -0.221_986_46, 0.878_152_3, 0.395_005_3],
        "t=2.5",
    );

    assert_eq!(track.rotations[16].time, 4.0);
    assert_quat_close(track.rotations[16].value.to_glam(), [-0.4, 0.2, 0.4, 0.8], "t=4.0");
}

#[test]
fn cubic_spline_morph_weights_match_gltf_hermite_formula() {
    let mut bin = Vec::new();
    for idx in [0u16, 1, 2] {
        bin.extend_from_slice(&idx.to_le_bytes());
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let pos_off = bin.len();
    push_f32s(&mut bin, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let m0_off = bin.len();
    push_f32s(&mut bin, &[0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.1, 0.0]);
    let m1_off = bin.len();
    push_f32s(&mut bin, &[0.0, 0.0, 0.0, 0.0, 0.1, 0.0, 0.1, 0.0, 0.0]);
    let times_off = bin.len();
    push_f32s(&mut bin, &[0.0, 2.0, 4.0, 6.0]);
    let weights_off = bin.len();
    let weights: [f32; 24] = [
        0.25, -0.25, 0.50, -0.50, 0.75, -0.75, // k = 0: in, val, out
        1.25, -1.25, 1.50, -1.50, 1.75, -1.75, // k = 1: in, val, out
        2.00, -2.00, 2.25, -2.25, 2.50, -2.50, // k = 2: in, val, out
        2.75, -2.75, 3.00, -3.00, 3.25, -3.25, // k = 3: in, val, out
    ];
    push_f32s(&mut bin, &weights);
    let weights_bytes = weights.len() * 4;

    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [{{"name": "Face", "mesh": 0}}],
            "meshes": [{{
                "extras": {{"targetNames": ["Smile", "Blink"]}},
                "primitives": [{{
                    "attributes": {{"POSITION": 1}},
                    "indices": 0,
                    "targets": [{{"POSITION": 2}}, {{"POSITION": 3}}]
                }}]
            }}],
            "animations": [{{
                "samplers": [{{"input": 4, "output": 5, "interpolation": "CUBICSPLINE"}}],
                "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "weights"}}}}]
            }}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5123, "type": "SCALAR", "count": 3}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 3,
                  "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]}},
                {{"bufferView": 2, "componentType": 5126, "type": "VEC3", "count": 3}},
                {{"bufferView": 3, "componentType": 5126, "type": "VEC3", "count": 3}},
                {{"bufferView": 4, "componentType": 5126, "type": "SCALAR", "count": 4, "min": [0.0], "max": [6.0]}},
                {{"bufferView": 5, "componentType": 5126, "type": "SCALAR", "count": 24}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 6}},
                {{"buffer": 0, "byteOffset": {pos_off}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {m0_off}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {m1_off}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {times_off}, "byteLength": 16}},
                {{"buffer": 0, "byteOffset": {weights_off}, "byteLength": {weights_bytes}}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);

    let resample_settings = ModelImportSettings {
        animation_sample_rate: 4.0,
        cubic_spline: CubicSplineMode::Resample,
        ..Default::default()
    };
    let resampled = build_document(&doc, &buffers, &[], &resolved(resample_settings)).unwrap();
    let tracks = &resampled.animations[0].morph_tracks;
    assert_eq!(tracks.len(), 2);
    // Tracks are sorted alphabetically: "Blink" (target 1) then "Smile" (target 0).
    let blink = &tracks[0];
    let smile = &tracks[1];
    assert_eq!(blink.target_name, "Blink");
    assert_eq!(smile.target_name, "Smile");

    // s = 0.25 on each segment (dt = 2.0): exact dyadic values from the Hermite formula.
    for (idx, time, expected_smile) in [(2, 0.5, 0.75), (10, 2.5, 1.921_875), (18, 4.5, 2.812_5)] {
        assert_eq!(smile.weights[idx].time, time);
        assert!(
            (smile.weights[idx].value - expected_smile).abs() < 1e-6,
            "smile t={time}: expected {expected_smile}, got {}",
            smile.weights[idx].value
        );
        assert_eq!(blink.weights[idx].time, time);
        assert!(
            (blink.weights[idx].value - (-expected_smile)).abs() < 1e-6,
            "blink t={time}: expected {}, got {}",
            -expected_smile,
            blink.weights[idx].value
        );
    }

    let keyframe_settings = ModelImportSettings {
        cubic_spline: CubicSplineMode::Keyframes,
        ..Default::default()
    };
    let keyframes = build_document(&doc, &buffers, &[], &resolved(keyframe_settings)).unwrap();
    let kf_tracks = &keyframes.animations[0].morph_tracks;
    assert_eq!(
        kf_tracks[0].weights.iter().map(|k| k.value).collect::<Vec<_>>(),
        vec![-0.50, -1.50, -2.25, -3.00]
    );
    assert_eq!(
        kf_tracks[1].weights.iter().map(|k| k.value).collect::<Vec<_>>(),
        vec![0.50, 1.50, 2.25, 3.00]
    );
}

fn assert_vec3_close(actual: glam::Vec3, expected: [f32; 3], label: &str) {
    let got = actual.to_array();
    for (idx, (a, e)) in got.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() < 1e-5,
            "{label} component {idx}: expected {expected:?}, got {got:?}"
        );
    }
}

#[test]
fn linear_and_step_vec3_channels_preserve_native_keys() {
    let mut bin = Vec::new();
    push_f32s(&mut bin, &[0.0, 1.0]);
    let trans_a_off = bin.len();
    push_f32s(&mut bin, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let scale_a_off = bin.len();
    push_f32s(&mut bin, &[1.0, 1.5, 2.0, 2.0, 3.0, 4.0]);
    let trans_b_off = bin.len();
    push_f32s(&mut bin, &[-1.0, 0.5, 2.5, 3.5, -2.0, 1.0]);

    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0, 1]}}],
            "nodes": [{{"name": "LinearMover"}}, {{"name": "StepMover"}}],
            "animations": [{{
                "samplers": [
                    {{"input": 0, "output": 1, "interpolation": "LINEAR"}},
                    {{"input": 0, "output": 2, "interpolation": "LINEAR"}},
                    {{"input": 0, "output": 3, "interpolation": "STEP"}}
                ],
                "channels": [
                    {{"sampler": 0, "target": {{"node": 0, "path": "translation"}}}},
                    {{"sampler": 1, "target": {{"node": 0, "path": "scale"}}}},
                    {{"sampler": 2, "target": {{"node": 1, "path": "translation"}}}}
                ]
            }}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "type": "SCALAR", "count": 2, "min": [0.0], "max": [1.0]}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 2}},
                {{"bufferView": 2, "componentType": 5126, "type": "VEC3", "count": 2}},
                {{"bufferView": 3, "componentType": 5126, "type": "VEC3", "count": 2}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 8}},
                {{"buffer": 0, "byteOffset": {trans_a_off}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {scale_a_off}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {trans_b_off}, "byteLength": 24}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);
    let model = build_document(&doc, &buffers, &[], &resolved(ModelImportSettings::default())).unwrap();

    let tracks = &model.animations[0].bone_tracks;
    assert_eq!(tracks.len(), 2);

    let linear = &tracks[0];
    assert_eq!(linear.interpolation, CurveInterpolation::Linear);
    assert_eq!(linear.translations.len(), 2);
    assert_eq!(linear.translations[0].time, 0.0);
    assert_eq!(linear.translations[0].value.to_array(), [1.0, 2.0, 3.0]);
    assert_eq!(linear.translations[1].time, 1.0);
    assert_eq!(linear.translations[1].value.to_array(), [4.0, 5.0, 6.0]);
    assert_eq!(linear.scales.len(), 2);
    assert_eq!(linear.scales[0].time, 0.0);
    assert_eq!(linear.scales[0].value.to_array(), [1.0, 1.5, 2.0]);
    assert_eq!(linear.scales[1].time, 1.0);
    assert_eq!(linear.scales[1].value.to_array(), [2.0, 3.0, 4.0]);

    let step = &tracks[1];
    assert_eq!(step.interpolation, CurveInterpolation::Step);
    assert_eq!(step.translations.len(), 2);
    assert_eq!(step.translations[0].time, 0.0);
    assert_eq!(step.translations[0].value.to_array(), [-1.0, 0.5, 2.5]);
    assert_eq!(step.translations[1].time, 1.0);
    assert_eq!(step.translations[1].value.to_array(), [3.5, -2.0, 1.0]);
}

#[test]
fn cubic_spline_translation_matches_gltf_hermite_formula() {
    let times = [0.0f32, 2.0, 4.0];
    let values: [[f32; 3]; 9] = [
        // k = 0: in, value, out
        [0.2, -0.4, 0.6],
        [1.0, 2.0, -1.0],
        [0.5, -1.0, 1.5],
        // k = 1: in, value, out
        [-0.5, 0.25, -0.75],
        [3.0, -2.0, 4.0],
        [1.0, 0.5, -0.5],
        // k = 2: in, value, out
        [0.0, 0.5, -1.0],
        [-1.0, 1.0, 2.0],
        [0.0, 0.0, 0.0],
    ];
    let mut bin = Vec::new();
    push_f32s(&mut bin, &times);
    let values_off = bin.len();
    for v in &values {
        push_f32s(&mut bin, v);
    }
    let values_bytes = values.len() * 12;
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [{{"name": "Bone"}}],
            "animations": [{{
                "samplers": [{{"input": 0, "output": 1, "interpolation": "CUBICSPLINE"}}],
                "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "translation"}}}}]
            }}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "type": "SCALAR", "count": 3, "min": [0.0], "max": [4.0]}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 9}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 12}},
                {{"buffer": 0, "byteOffset": {values_off}, "byteLength": {values_bytes}}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);

    let settings = ModelImportSettings {
        animation_sample_rate: 4.0,
        cubic_spline: CubicSplineMode::Resample,
        ..Default::default()
    };
    let model = build_document(&doc, &buffers, &[], &resolved(settings)).unwrap();

    let track = &model.animations[0].bone_tracks[0];
    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert_eq!(track.translations.len(), 17);

    assert_eq!(track.translations[0].time, 0.0);
    assert_vec3_close(track.translations[0].value.to_glam(), [1.0, 2.0, -1.0], "t=0.0");

    // s = 0.25 on [0.0, 2.0] (dt = 2.0): h00 = 27/32, h10*dt = 9/32, h01 = 5/32, h11*dt = -3/32.
    assert_eq!(track.translations[2].time, 0.5);
    assert_vec3_close(track.translations[2].value.to_glam(), [1.5, 1.070_312_5, 0.273_437_5], "t=0.5");

    // s = 0.25 on [2.0, 4.0] (dt = 2.0): pins segment 1 and cubic_out_vec3(values, 1).
    assert_eq!(track.translations[10].time, 2.5);
    assert_vec3_close(track.translations[10].value.to_glam(), [2.656_25, -1.437_5, 3.640_625], "t=2.5");

    assert_eq!(track.translations[16].time, 4.0);
    assert_vec3_close(track.translations[16].value.to_glam(), [-1.0, 1.0, 2.0], "t=4.0");
}
