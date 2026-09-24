use super::*;
use crate::graph::node::DEFAULT_STEERING_HALF_LIFE;
use crate::skeleton::BoneTransform;
use glam::Quat;

fn chain(bones: u16) -> Skeleton {
    Skeleton::new(
        (0..bones).map(|bone| format!("bone_{bone}")).collect(),
        (0..bones as i16).map(|bone| bone - 1).collect(),
        vec![BoneTransform::IDENTITY; bones as usize],
        vec![Mat4::IDENTITY; bones as usize],
    )
}

fn schema(
    skeleton: &Skeleton,
    bones: Vec<u16>,
    times: Vec<f32>,
) -> Result<MotionFeatureSchema, &'static str> {
    MotionFeatureSchema::new(
        AssetId::new(),
        skeleton,
        bones,
        times,
        FeatureWeights::default(),
    )
}

fn config(pose_weight: f32, trajectory_weight: f32) -> MotionMatchConfig {
    MotionMatchConfig {
        pose_weight,
        trajectory_weight,
        query_rate: 1,
        inertialize_duration: 0.0,
        change_threshold: 0.0,
        async_queries: false,
        desired_velocity_param: None,
        desired_facing_param: None,
        steering_half_life: DEFAULT_STEERING_HALF_LIFE,
    }
}

#[test]
fn schema_rejects_invalid_bones_times_weights_and_normalization() {
    let skeleton = chain(3);
    assert_eq!(
        schema(&skeleton, vec![1, 1], vec![0.5]).unwrap_err(),
        "pose bones must be unique"
    );
    assert_eq!(
        schema(&skeleton, vec![3], vec![0.5]).unwrap_err(),
        "pose bone index exceeds the skeleton"
    );
    for times in [
        vec![0.0],
        vec![0.5, 0.5],
        vec![0.5, 0.2],
        vec![f32::NAN],
        vec![f32::INFINITY],
    ] {
        assert_eq!(
            schema(&skeleton, vec![0], times).unwrap_err(),
            "trajectory times must be finite, positive and strictly increasing"
        );
    }
    assert_eq!(
        schema(&skeleton, Vec::new(), Vec::new()).unwrap_err(),
        "the feature schema has no pose bones or trajectory times"
    );
    let weights = FeatureWeights {
        trajectory_facings: -1.0,
        ..FeatureWeights::default()
    };
    assert_eq!(
        MotionFeatureSchema::new(AssetId::NIL, &skeleton, vec![0], vec![0.5], weights).unwrap_err(),
        "feature weights must be finite and non-negative"
    );
    assert_eq!(
        schema(&skeleton, vec![2], Vec::new()).unwrap().dimension(),
        6
    );
    assert_eq!(
        schema(&skeleton, Vec::new(), vec![0.5, 1.0])
            .unwrap()
            .dimension(),
        8
    );

    let valid = schema(&skeleton, vec![2], vec![0.5]).unwrap();
    let mut short_mean = valid.clone();
    short_mean.mean.pop();
    let mut zero_scale = valid.clone();
    zero_scale.scales[1] = 0.0;
    for invalid in [short_mean, zero_scale] {
        assert_eq!(
            invalid.validate(),
            Err("feature normalization does not match the schema")
        );
    }
}

#[test]
fn schema_matches_only_the_hierarchy_it_was_baked_for() {
    let skeleton = chain(3);
    let schema = schema(&skeleton, vec![2], vec![0.5]).unwrap();
    assert!(schema.matches(&skeleton));
    let mut renamed = chain(3);
    renamed.bone_names[2] = "other".into();
    let mut reparented = chain(3);
    reparented.parent_indices[2] = 0;
    for other in [renamed, reparented, chain(2), chain(4)] {
        assert!(!schema.matches(&other));
    }
}

#[test]
fn cost_weights_each_group_and_rejects_foreign_lengths() {
    let weights = FeatureWeights {
        pose_positions: 1.0,
        pose_velocities: 2.0,
        trajectory_positions: 3.0,
        trajectory_facings: 4.0,
    };
    let schema =
        MotionFeatureSchema::new(AssetId::NIL, &chain(1), vec![0], vec![0.5], weights).unwrap();
    let query = vec![0.0; 10];
    let mut frame = vec![0.0; 10];
    // One unit of distance in the first dimension of each group.
    for index in [0, 3, 6, 8] {
        frame[index] = 1.0;
    }
    assert_eq!(
        schema.cost(&query, &frame, &config(10.0, 100.0)),
        Some(10.0 + 20.0 + 300.0 + 400.0)
    );
    assert_eq!(schema.cost(&query[..9], &frame, &config(1.0, 1.0)), None);
    let long = [frame.as_slice(), &[0.0]].concat();
    assert_eq!(schema.cost(&query, &long, &config(1.0, 1.0)), None);
}

#[test]
fn root_motion_trajectory_points_are_in_the_starting_frame() {
    let point = TrajectoryPoint::from_root_motion(RootMotionDelta {
        translation: Vec3::new(1.0, 5.0, 2.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    });
    assert_eq!(point.position, Vec2::new(1.0, 2.0));
    assert!(point.facing.abs_diff_eq(Vec2::X, 1e-6));
    assert_eq!(
        TrajectoryPoint::from_root_motion(RootMotionDelta::default()).facing,
        Vec2::Y
    );
}

#[test]
fn encode_reads_schema_bones_in_character_space_and_normalizes() {
    let skeleton = chain(3);
    let mut schema = schema(&skeleton, vec![2], vec![0.5]).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    for transform in &mut pose.transforms {
        transform.translation = Vec3::X;
    }
    let mut previous = pose.clone();
    previous.transforms[0].translation = Vec3::X * 0.5;
    let trajectory = [TrajectoryPoint {
        position: Vec2::new(0.0, 1.0),
        facing: Vec2::Y,
    }];

    assert_eq!(
        schema.encode(&skeleton, &pose, Some(&previous), 0.5, &trajectory),
        [3.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0]
    );
    assert_eq!(
        schema.encode(&skeleton, &pose, None, 0.5, &trajectory)[3..6],
        [0.0; 3]
    );
    assert_eq!(
        schema.encode(&skeleton, &pose, Some(&previous), 0.0, &trajectory)[3..6],
        [0.0; 3]
    );

    schema.mean[0] = 1.0;
    schema.scales = [2.0, 1.0, 1.0, 0.5];
    let encoded = schema.encode(&skeleton, &pose, Some(&previous), 0.5, &trajectory);
    assert_eq!((encoded[0], encoded[9]), (1.0, 2.0));
}

#[cfg(feature = "authoring")]
#[test]
fn normalization_scales_each_group_by_its_spread() {
    let mut schema = schema(&chain(1), vec![0], vec![0.5]).unwrap();
    let mut features = vec![0.0; 20];
    features[0] = 1.0;
    features[10] = 3.0;
    features[9] = 1.0;
    features[19] = 1.0;

    schema.fit_normalization(&mut features);

    // Two frames of three pose-position dimensions; only one of them moves by ±1.
    assert!((schema.scales[0] - (2.0_f32 / 6.0).sqrt()).abs() < 1e-6);
    assert_eq!(schema.scales[1..], [1.0; 3]);
    assert_eq!((schema.mean[0], schema.mean[9]), (2.0, 1.0));
    assert!((features[0] + 3.0_f32.sqrt()).abs() < 1e-5);
    assert!((features[10] - 3.0_f32.sqrt()).abs() < 1e-5);
    assert_eq!((features[9], features[19]), (0.0, 0.0));
    assert_eq!(schema.validate(), Ok(()));
}

#[test]
fn group_costs_split_the_cost_by_feature_group() {
    let weights = FeatureWeights {
        pose_positions: 1.0,
        pose_velocities: 2.0,
        trajectory_positions: 3.0,
        trajectory_facings: 4.0,
    };
    let schema =
        MotionFeatureSchema::new(AssetId::NIL, &chain(1), vec![0], vec![0.5], weights).unwrap();
    let weighted = config(10.0, 100.0);
    let mut frame = vec![0.0; 10];
    for index in [0, 3, 6, 8] {
        frame[index] = 1.0;
    }
    assert_eq!(
        schema.group_costs(&[0.0; 10], &frame, &weighted),
        Some([10.0, 20.0, 300.0, 400.0])
    );

    let query: Vec<f32> = (0..10).map(|index| (index as f32 * 1.3).sin()).collect();
    let frame: Vec<f32> = (0..10)
        .map(|index| (index as f32 * 0.7).cos() * 2.0)
        .collect();
    let costs = schema.group_costs(&query, &frame, &weighted).unwrap();
    // Group weight times node weight: 1 * 10, 2 * 10, 3 * 100 and 4 * 100.
    let scales = [10.0, 20.0, 300.0, 400.0];
    for ((cost, range), scale) in costs.iter().zip([0..3, 3..6, 6..8, 8..10]).zip(scales) {
        let distance: f64 = range
            .map(|index| (f64::from(query[index]) - f64::from(frame[index])).powi(2))
            .sum();
        let expected = scale * distance;
        assert!(
            (f64::from(*cost) - expected).abs() <= expected * 1e-6,
            "{cost} != {expected}"
        );
    }
    let cost = schema.cost(&query, &frame, &weighted).unwrap();
    assert_eq!(costs.iter().sum::<f32>().to_bits(), cost.to_bits());
    assert_eq!(schema.group_costs(&query[..9], &frame, &weighted), None);
    let long = [frame.as_slice(), &[0.0]].concat();
    assert_eq!(schema.group_costs(&query, &long, &weighted), None);
}
