//! Gameplay steers the MotionMatch node through Vec3 parameters: the query
//! trajectory bends from the entity's current motion toward the request.

use super::*;
use crate::motion_matching::trajectory::entity_trajectory;

const FORWARD: u16 = 0;
const TURNING: u16 = 1;
/// Walking speed of both clips, m/s.
const SPEED: f32 = 1.5;
/// How fast the turning clip turns toward +X, rad/s.
const TURN_RATE: f32 = 2.5;

/// A clip that walks at `SPEED` along an arc turning toward +X at `TURN_RATE`,
/// keyed at every database frame so each baked root-motion delta lies on the arc.
fn turning_clip(skeleton_id: AssetId) -> AnimationClip3D {
    let mut clip = clip(skeleton_id, Vec3::ZERO, 0.0, STRIDE);
    let (translations, rotations) = (0..=(DURATION * SAMPLE_RATE) as u32)
        .map(|frame| {
            let time = frame as f32 / SAMPLE_RATE;
            let yaw = TURN_RATE * time;
            let value = Vec3::new(1.0 - yaw.cos(), 0.0, yaw.sin()) * (SPEED / TURN_RATE);
            let rotation = Quat::from_rotation_y(yaw);
            (
                Keyframe { time, value },
                Keyframe {
                    time,
                    value: rotation,
                },
            )
        })
        .unzip();
    clip.root_motion = Some(RootMotionTrack {
        translations: AnimationCurve::new(translations, InterpolationMode::Linear),
        rotations: AnimationCurve::new(rotations, InterpolationMode::Linear),
    });
    clip
}

/// A database of walking straight on (FORWARD) and walking a turn (TURNING).
fn steering_fixture() -> Fixture {
    let skeleton_id = AssetId::new();
    fixture_of(
        skeleton_id,
        [
            clip(skeleton_id, Vec3::Z * SPEED * DURATION, 0.0, STRIDE),
            turning_clip(skeleton_id),
        ],
    )
}

/// Parameters holding a desired velocity at Vec3 index 0 and a desired facing at 1.
fn requests(velocity: Vec3, facing: Vec3) -> AnimationParameters {
    AnimationParameters::new(&ParameterLayout {
        vec3_names: HashMap::from([("desiredVelocity".into(), 0), ("desiredFacing".into(), 1)]),
        vec3_defaults: vec![velocity, facing],
        ..ParameterLayout::default()
    })
}

fn steered(velocity: Option<u16>, facing: Option<u16>) -> MotionMatchConfig {
    MotionMatchConfig {
        desired_velocity_param: velocity,
        desired_facing_param: facing,
        ..config(false)
    }
}

fn yawed(yaw: f32) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), Vec3::new(4.0, 0.5, -2.0))
}

impl Fixture {
    fn steered_query(
        &self,
        history: &History,
        config: &MotionMatchConfig,
        params: &AnimationParameters,
    ) -> Vec<f32> {
        motion_query(
            &self.context(&self.skeleton, history.global),
            &self.database.schema,
            config,
            params,
            &history.pose,
            Some(&history.previous),
            Some(history.previous_global),
        )
    }

    /// Play a node steered by a desired velocity of `desired` (world space)
    /// once from `history`; returns the clip it selected.
    fn steer(&self, history: &History, desired: Vec3) -> u16 {
        let nodes = [
            GraphNode::MotionMatch {
                db_id: self.database_id,
                config: steered(Some(0), None),
                state_offset: 0,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ];
        let mut instance = history.instance();
        let mut arena = PoseArena::new(1, self.skeleton.bone_count);
        let result = evaluate_detailed_with_instance(
            &nodes,
            &mut instance,
            &requests(desired, Vec3::ZERO),
            &mut arena,
            &self.context(&self.skeleton, history.global),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        read_u16(&instance.state, MOTION_MATCH_CLIP_OFFSET)
    }
}

#[test]
fn a_turn_request_selects_the_turning_clip() {
    let fixture = steering_fixture();
    let db = &fixture.database;
    let time = db.clip_times[nearest_frame(db, FORWARD, 1.0).unwrap()];
    let forward = Vec3::Z * SPEED;
    let quarter_turn = Quat::from_rotation_y(FRAC_PI_2) * forward;
    for yaw in [0.0, FRAC_PI_2, -2.3] {
        let rotation = Quat::from_rotation_y(yaw);
        let history = fixture.history(FORWARD, time, yawed(yaw));
        // Asked to keep walking, the node keeps the forward clip.
        assert_eq!(
            fixture.steer(&history, rotation * forward),
            FORWARD,
            "yaw {yaw}"
        );
        // Asked to head a quarter turn toward +X, it picks up the clip turning that way.
        assert_eq!(
            fixture.steer(&history, rotation * quarter_turn),
            TURNING,
            "yaw {yaw}"
        );
        // The mirrored request fits the turn worse than walking on.
        assert_eq!(
            fixture.steer(&history, rotation * -quarter_turn),
            FORWARD,
            "yaw {yaw}"
        );
    }
}

#[test]
fn without_steering_parameters_the_query_is_the_extrapolated_one() {
    let fixture = steering_fixture();
    let db = &fixture.database;
    // Values the node is not wired to must not leak into the query.
    let params = requests(Vec3::X * 3.0, Vec3::NEG_Z);
    for clip in [FORWARD, TURNING] {
        for global in [Mat4::IDENTITY, yawed(-2.3)] {
            let history = fixture.history(clip, 1.0, global);
            let dt = 1.0 / SAMPLE_RATE;
            let trajectory = entity_trajectory(
                &db.schema.trajectory_times,
                Some(global),
                Some(history.previous_global),
                dt,
                None,
            );
            let expected = db.schema.encode(
                &fixture.skeleton,
                &history.pose,
                Some(&history.previous),
                dt,
                &trajectory,
            );
            assert_eq!(
                fixture.steered_query(&history, &config(false), &params),
                expected,
                "clip {clip}"
            );
        }
    }
}

#[test]
fn requests_are_read_in_world_space() {
    let fixture = steering_fixture();
    let db = &fixture.database;
    let time = db.clip_times[nearest_frame(db, TURNING, 1.0).unwrap()];
    let config = steered(Some(0), Some(1));
    let (velocity, facing) = (Vec3::new(1.2, 0.0, 0.4), Vec3::new(-1.0, 0.0, 0.5));
    // Y is ignored: only the horizontal part of a request steers.
    let query = |yaw: f32| {
        let rotation = Quat::from_rotation_y(yaw);
        let params = requests(
            rotation * velocity + Vec3::Y * 3.0,
            rotation * facing - Vec3::Y,
        );
        fixture.steered_query(
            &fixture.history(TURNING, time, yawed(yaw)),
            &config,
            &params,
        )
    };
    let facing_z = query(0.0);
    assert_ne!(
        facing_z,
        fixture.query(&fixture.history(TURNING, time, yawed(0.0)))
    );
    for yaw in [FRAC_PI_2, PI, -2.3] {
        let steered = query(yaw);
        assert!(
            steered
                .iter()
                .zip(&facing_z)
                .all(|(a, b)| (a - b).abs() < 1e-4),
            "yaw {yaw}: {steered:?} != {facing_z:?}"
        );
    }

    // Without an entity transform the request already is in the entity frame.
    let history = fixture.history(TURNING, time, Mat4::IDENTITY);
    let params = requests(velocity, facing);
    let placed = motion_query(
        &fixture.context(&fixture.skeleton, Mat4::IDENTITY),
        &db.schema,
        &config,
        &params,
        &history.pose,
        Some(&history.previous),
        Some(Mat4::IDENTITY),
    );
    let unplaced = motion_query(
        &EvalContext {
            entity_global: None,
            ..fixture.context(&fixture.skeleton, Mat4::IDENTITY)
        },
        &db.schema,
        &config,
        &params,
        &history.pose,
        Some(&history.previous),
        None,
    );
    assert_eq!(unplaced, placed);
}
