use super::*;

#[test]
fn the_preview_shows_what_the_search_ranked_and_what_plays() {
    let mut project = Project::new();
    project.create_with_pose();

    let preview = project.at(0.5);

    let query = preview.query.as_ref().unwrap();
    assert!(query.candidates.len() > 1);
    let costs: Vec<_> = query.candidates.iter().map(|one| one.cost).collect();
    assert!(costs.windows(2).all(|pair| pair[0] <= pair[1]), "{costs:?}");
    for candidate in &query.candidates {
        assert_eq!(candidate.clip_id, project.clip);
        assert!((0.0..=1.0).contains(&candidate.time), "{candidate:?}");
        let sum: f32 = candidate.group_costs.iter().sum();
        assert!((sum - candidate.cost).abs() < 1e-3, "{candidate:?}");
    }
    assert_eq!(query.seconds_since_query, 0.0);
    let playback = preview.playback.as_ref().unwrap();
    assert_eq!(playback.clip_id, project.clip);
    assert_eq!(playback.clip_index, 0);
    // The pose moved off the rest pose, as far as the clip it plays has risen.
    let expected = 1.0 + playback.cursor;
    assert!((joint_y(&preview) - expected).abs() < 0.1, "{preview:?}");
}

#[test]
fn scrubbing_back_shows_the_same_pose_as_reaching_the_time_forward() {
    let mut project = Project::new();
    project.create_with_pose();

    let reached = project.at(0.25);
    project.at(0.75);
    let scrubbed = project.at(0.25);

    assert_ne!(scrubbed.revision, reached.revision);
    assert_eq!(joint_y(&scrubbed), joint_y(&reached));
    assert_eq!(scrubbed.playback, reached.playback);
    assert_eq!(scrubbed.query, reached.query);
}

#[test]
fn an_edit_keeps_the_time_being_looked_at() {
    let mut project = Project::new();
    project.create_with_pose();
    project.at(0.5);

    project.edit(MotionDatabaseEdit::AddTrajectoryTime(0.8));

    assert_eq!(project.panel().preview.unwrap().time, 0.5);
}

#[test]
fn search_settings_change_what_the_preview_finds_and_are_not_saved() {
    let mut project = Project::new();
    project.create_with_pose();
    assert!(project.session.apply_motion_database().is_success());
    let path = project.panel().source_path;
    let saved = std::fs::read(&path).unwrap();
    let revision = project.panel().revision;

    let weighted = project.at(0.5).query.unwrap();
    assert!(
        weighted
            .candidates
            .iter()
            .any(|one| one.group_costs[0] > 0.0),
        "{weighted:?}"
    );

    project.search(|settings| settings.pose_weight = 0.0);
    let unweighted = project.panel().preview.unwrap().query.unwrap();
    for candidate in &unweighted.candidates {
        assert_eq!(candidate.group_costs[0], 0.0, "{candidate:?}");
        assert_eq!(candidate.group_costs[1], 0.0, "{candidate:?}");
    }
    project.search(|settings| settings.pose_weight = 1.0);

    let standing = project.panel().preview.unwrap().query.unwrap();
    project.search(|settings| settings.desired_velocity = [1.0, 0.0]);
    let moving = project.panel().preview.unwrap().query.unwrap();
    assert!(
        moving.candidates[0].group_costs[2] > standing.candidates[0].group_costs[2],
        "{moving:?} {standing:?}"
    );

    assert_eq!(project.panel().revision, revision);
    assert!(!project.panel().dirty);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn a_search_on_a_slower_rate_keeps_showing_the_last_one() {
    let mut project = Project::new();
    project.create_with_pose();
    assert_eq!(project.at(0.05).query.unwrap().seconds_since_query, 0.0,);

    project.search(|settings| settings.query_rate = 30);

    let query = project.panel().preview.unwrap().query.unwrap();
    assert!(!query.candidates.is_empty());
    assert!(query.seconds_since_query > 0.0, "{query:?}");
    assert!(query.accepted);
}

#[test]
fn a_change_threshold_keeps_the_playing_frame_through_a_better_result() {
    let mut project = Project::new();
    project.create_with_pose();
    project.search(|settings| settings.change_threshold = 1000.0);

    let query = project.at(0.5).query.unwrap();

    assert!(!query.accepted, "{query:?}");
}

#[test]
fn settings_that_cannot_run_are_refused_and_kept_out() {
    let mut project = Project::new();
    project.create();
    let settings = project.panel().settings;

    for bad in [
        MotionSearchSettings {
            query_rate: 0,
            ..settings.clone()
        },
        MotionSearchSettings {
            pose_weight: -1.0,
            ..settings.clone()
        },
        MotionSearchSettings {
            steering_half_life: 0.0,
            ..settings.clone()
        },
        MotionSearchSettings {
            desired_velocity: [f32::NAN, 0.0],
            ..settings.clone()
        },
    ] {
        let refused = project.session.set_motion_database_settings(bad);
        assert!(!refused.is_success(), "{refused:?}");
    }
    assert_eq!(project.panel().settings, settings);
}
