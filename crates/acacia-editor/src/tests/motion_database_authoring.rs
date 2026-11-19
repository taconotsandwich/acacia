use acacia_core::AssetId;

use super::*;

fn document() -> MotionDatabaseDocument {
    MotionDatabaseDocument::new(MotionDatabaseSource::new(
        AssetId::new(),
        MotionDatabaseBuildConfig {
            sample_rate: 30.0,
            pose_bones: vec!["joint".into()],
            trajectory_times: vec![0.2, 0.4],
            weights: FeatureWeights::default(),
        },
        vec![MotionDatabaseClip {
            clip_id: AssetId::new(),
            retarget: None,
        }],
    ))
    .unwrap()
}

fn text(document: &MotionDatabaseDocument) -> &str {
    std::str::from_utf8(document.source_bytes()).unwrap()
}

#[test]
fn an_edit_keeps_comments_on_what_it_did_not_touch() {
    let document = document();
    let source = format!(
        "# Header note\n{}",
        text(&document).replace("sample_rate = ", "# Rate note\nsample_rate = ")
    );
    let document = MotionDatabaseDocument::parse(source.as_bytes()).unwrap();

    let edited = document
        .edited(MotionDatabaseEdit::AddTrajectoryTime(0.6))
        .unwrap();

    assert_eq!(edited.source().config.trajectory_times, vec![0.2, 0.4, 0.6]);
    assert!(text(&edited).contains("# Header note"));
    assert!(text(&edited).contains("# Rate note"));
}

#[test]
fn a_saved_number_reads_as_it_was_typed() {
    let edited = document()
        .edited(MotionDatabaseEdit::SetTrajectoryTime {
            index: 0,
            time: 0.3,
        })
        .unwrap();

    assert!(text(&edited).contains("0.3"), "{}", text(&edited));
    assert!(!text(&edited).contains("0.3000"), "{}", text(&edited));
}

#[test]
fn every_part_of_a_source_can_be_edited() {
    let skeleton = AssetId::new();
    let clip = MotionDatabaseClip {
        clip_id: AssetId::new(),
        retarget: Some(MotionDatabaseRetarget {
            map: AssetId::new(),
            source_skeleton: AssetId::new(),
        }),
    };
    let weights = FeatureWeights {
        pose_positions: 2.0,
        ..FeatureWeights::default()
    };

    let edited = [
        MotionDatabaseEdit::Skeleton(skeleton),
        MotionDatabaseEdit::SampleRate(20.0),
        MotionDatabaseEdit::Weights(weights),
        MotionDatabaseEdit::AddPoseBone("root".into()),
        MotionDatabaseEdit::SetPoseBone {
            index: 0,
            bone: "hip".into(),
        },
        MotionDatabaseEdit::RemovePoseBone { index: 1 },
        MotionDatabaseEdit::RemoveTrajectoryTime { index: 0 },
        MotionDatabaseEdit::AddClip(clip),
        MotionDatabaseEdit::RemoveClip { index: 0 },
    ]
    .into_iter()
    .fold(document(), |document, edit| document.edited(edit).unwrap());

    let reread = MotionDatabaseDocument::parse(edited.source_bytes()).unwrap();
    let source = reread.source();
    assert_eq!(source.skeleton, skeleton);
    assert_eq!(source.config.sample_rate, 20.0);
    assert_eq!(source.config.weights, weights);
    assert_eq!(source.config.pose_bones, vec!["hip".to_owned()]);
    assert_eq!(source.config.trajectory_times, vec![0.4]);
    assert_eq!(source.clips, vec![clip]);
}

#[test]
fn a_row_that_is_gone_says_so_and_changes_nothing() {
    let document = document();
    for (edit, expected) in [
        (
            MotionDatabaseEdit::RemovePoseBone { index: 1 },
            "pose bone 1 does not exist",
        ),
        (
            MotionDatabaseEdit::SetTrajectoryTime {
                index: 2,
                time: 1.0,
            },
            "trajectory time 2 does not exist",
        ),
        (
            MotionDatabaseEdit::RemoveClip { index: 1 },
            "database clip 1 does not exist",
        ),
    ] {
        assert_eq!(document.edited(edit).unwrap_err().to_string(), expected);
    }
}

#[test]
fn a_changed_saved_source_is_refused() {
    let saved = document();
    let changed = saved.edited(MotionDatabaseEdit::SampleRate(20.0)).unwrap();

    assert!(
        MotionDatabaseDocument::check_saved_source(saved.source_bytes(), saved.source_bytes())
            .is_ok()
    );
    assert!(matches!(
        MotionDatabaseDocument::check_saved_source(saved.source_bytes(), changed.source_bytes()),
        Err(MotionDatabaseAuthoringError::ExternalSourceChange)
    ));
}
