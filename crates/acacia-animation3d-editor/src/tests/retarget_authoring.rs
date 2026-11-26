use super::*;
use acacia_animation3d::BoneTransform;
use acacia_animation3d::retarget::{BonePath, RetargetTranslation};
use glam::Mat4;

fn mapping() -> RetargetBoneMapping {
    RetargetBoneMapping {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
        optional: false,
        translation: RetargetTranslation::RestPose,
        relative_scale: false,
    }
}

fn document() -> RetargetMapDocument {
    RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![mapping()],
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })
    .unwrap()
}

fn skeleton() -> Skeleton {
    Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    )
}

#[test]
fn typed_edits_preserve_unrelated_comments_and_validate_with_the_runtime_compiler() {
    let original = document();
    let text = String::from_utf8(original.bytes)
        .unwrap()
        .replace(
            "translation_scale = 1.0",
            "translation_scale = 1.0 # project units",
        )
        .replace(
            "[[map.mappings]]",
            "# root motion ownership\n[[map.mappings]]",
        );
    let original = RetargetMapDocument::parse(text.as_bytes()).unwrap();
    let changed = original
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    let text = std::str::from_utf8(changed.source_bytes()).unwrap();
    assert!(text.contains("translation_scale = 2.0 # project units"));
    assert!(text.contains("# root motion ownership\n[[map.mappings]]"));
    assert_eq!(original.descriptor().translation_scale, 1.0);
    assert_eq!(changed.descriptor().translation_scale, 2.0);
    changed.validate(&skeleton(), &skeleton()).unwrap();
    let invalid = changed
        .edited(RetargetMapEdit::TranslationScale(0.0))
        .unwrap();
    assert!(invalid.validate(&skeleton(), &skeleton()).is_err());
}

#[test]
fn mapping_edits_round_trip_empty_and_populated_tables_without_mutating_the_original() {
    let original = document();
    let changed = original
        .edited(RetargetMapEdit::RemoveMapping { index: 0 })
        .unwrap();
    assert!(changed.descriptor().mappings.is_empty());
    let changed = changed
        .edited(RetargetMapEdit::AppendMapping(mapping()))
        .unwrap();
    assert_eq!(changed.descriptor().mappings.len(), 1);
    changed.validate(&skeleton(), &skeleton()).unwrap();
    let mut replacement = mapping();
    replacement.source = BonePath::new(["root", "hand/left"]);
    let changed = changed
        .edited(RetargetMapEdit::SetMapping {
            index: 0,
            mapping: replacement,
        })
        .unwrap();
    assert_eq!(
        changed.descriptor().mappings[0].source.0,
        ["root", "hand/left"]
    );
    assert!(changed.validate(&skeleton(), &skeleton()).is_err());
    assert_eq!(original.descriptor().mappings[0].source.0, ["root"]);
    assert!(matches!(
        original.edited(RetargetMapEdit::RemoveMapping { index: 1 }),
        Err(RetargetAuthoringError::MappingIndex(1))
    ));
}

fn chain() -> RetargetChainMapping {
    RetargetChainMapping {
        source: RetargetChain {
            root: BonePath::new(["root"]),
            tip: BonePath::new(["root", "hand"]),
        },
        target: RetargetChain {
            root: BonePath::new(["root"]),
            tip: BonePath::new(["root", "arm", "hand"]),
        },
        optional: false,
        translation: RetargetTranslation::RestPose,
        relative_scale: false,
        goal: None,
    }
}

#[test]
fn chain_edits_keep_the_row_comments_and_a_cleared_goal_leaves_the_source() {
    let appended = document()
        .edited(RetargetMapEdit::AppendChain(chain()))
        .unwrap();
    assert_eq!(appended.descriptor().chains, [chain()]);
    let text = std::str::from_utf8(appended.source_bytes())
        .unwrap()
        .replace("[[map.chains]]", "# the left arm\n[[map.chains]]");
    let commented = RetargetMapDocument::parse(text.as_bytes()).unwrap();

    let mut with_goal = chain();
    with_goal.optional = true;
    with_goal.goal = Some(RetargetGoal {
        space: RetargetGoalSpace::Model,
        weight: 0.5,
    });
    let changed = commented
        .edited(RetargetMapEdit::SetChain {
            index: 0,
            mapping: with_goal.clone(),
        })
        .unwrap();
    assert_eq!(changed.descriptor().chains, [with_goal]);
    let text = std::str::from_utf8(changed.source_bytes()).unwrap();
    assert!(text.contains("# the left arm\n[[map.chains]]"), "{text}");

    let cleared = changed
        .edited(RetargetMapEdit::SetChain {
            index: 0,
            mapping: chain(),
        })
        .unwrap();
    assert_eq!(cleared.descriptor().chains, [chain()]);
    let text = std::str::from_utf8(cleared.source_bytes()).unwrap();
    assert!(!text.contains("goal"), "{text}");
    assert!(text.contains("# the left arm\n[[map.chains]]"), "{text}");

    assert!(matches!(
        cleared.edited(RetargetMapEdit::RemoveChain { index: 1 }),
        Err(RetargetAuthoringError::MappingIndex(1))
    ));
    let removed = cleared
        .edited(RetargetMapEdit::RemoveChain { index: 0 })
        .unwrap();
    assert!(removed.descriptor().chains.is_empty());
    assert_eq!(removed.descriptor().mappings, [mapping()]);
    let reread = RetargetMapDocument::parse(removed.source_bytes()).unwrap();
    assert!(reread.descriptor().chains.is_empty());
}

#[test]
fn root_motion_requires_an_explicit_mapped_pair_and_can_be_removed_again() {
    let original = document();
    let pair = RetargetRootMotion {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
    };
    let changed = original
        .edited(RetargetMapEdit::RootMotion(Some(pair)))
        .unwrap();
    assert!(
        changed
            .validate(&skeleton(), &skeleton())
            .unwrap()
            .transfers_root_motion()
    );
    let changed = changed.edited(RetargetMapEdit::RootMotion(None)).unwrap();
    assert!(
        !changed
            .validate(&skeleton(), &skeleton())
            .unwrap()
            .transfers_root_motion()
    );
}

#[test]
fn saved_source_conflicts_are_detected_even_when_a_draft_is_valid() {
    let original = document();
    let changed = original
        .edited(RetargetMapEdit::UnmappedBones(UnmappedBonePolicy::RestPose))
        .unwrap();
    RetargetMapDocument::check_saved_source(original.source_bytes(), original.source_bytes())
        .unwrap();
    assert!(matches!(
        RetargetMapDocument::check_saved_source(original.source_bytes(), changed.source_bytes()),
        Err(RetargetAuthoringError::ExternalSourceChange)
    ));
}

#[test]
fn exact_path_matching_does_not_guess_leaf_names_or_ambiguous_paths() {
    let pose = |paths: Vec<Vec<&str>>| SkeletonPoseView {
        bones: paths
            .into_iter()
            .enumerate()
            .map(|(index, path)| acacia_editor::state::SkeletonBoneView {
                index,
                parent: None,
                path: path.into_iter().map(str::to_string).collect(),
                rest_translation: [0.0; 3],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0; 3],
                rest_model: Mat4::IDENTITY.to_cols_array(),
                inverse_bind: Mat4::IDENTITY.to_cols_array(),
                bind_model: Mat4::IDENTITY.to_cols_array(),
            })
            .collect(),
        bounds_min: [0.0; 3],
        bounds_max: [0.0; 3],
    };
    let source = pose(vec![
        vec!["root"],
        vec!["root", "left", "tip"],
        vec!["root", "right", "tip"],
        vec!["root", "ambiguous"],
        vec!["root", "ambiguous"],
    ]);
    let target = pose(vec![
        vec!["root"],
        vec!["root", "left", "tip"],
        vec!["root", "right", "tip"],
        vec!["different", "left", "tip"],
        vec!["root", "ambiguous"],
    ]);
    let original = document();
    let changed = original.match_exact_paths(&source, &target).unwrap();
    assert_eq!(
        changed
            .descriptor()
            .mappings
            .iter()
            .map(|mapping| mapping.target.0.clone())
            .collect::<Vec<_>>(),
        vec![
            vec!["root"],
            vec!["root", "left", "tip"],
            vec!["root", "right", "tip"]
        ]
    );
    assert_eq!(original.descriptor().mappings.len(), 1);
    let repeat = changed.match_exact_paths(&source, &target).unwrap();
    assert_eq!(repeat.source_bytes(), changed.source_bytes());

    // A bone a chain walks through is already driven.
    let without_root = original
        .edited(RetargetMapEdit::RemoveMapping { index: 0 })
        .unwrap();
    let mut left = chain();
    left.source = RetargetChain {
        root: BonePath::new(["root"]),
        tip: BonePath::new(["root", "left", "tip"]),
    };
    left.target = left.source.clone();
    let chained = without_root
        .edited(RetargetMapEdit::AppendChain(left))
        .unwrap()
        .match_exact_paths(&source, &target)
        .unwrap();
    assert_eq!(
        chained
            .descriptor()
            .mappings
            .iter()
            .map(|mapping| mapping.target.0.clone())
            .collect::<Vec<_>>(),
        vec![vec!["root", "right", "tip"]]
    );
}

#[test]
fn unapplied_history_restores_exact_bytes_and_apply_starts_a_new_draft_history() {
    let original = document();
    let saved = original.source_bytes().to_vec();
    let mut session = RetargetEditorSession::new(AssetId::new(), "map.acaciadata".into(), original);
    let edited = session
        .document()
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    assert!(session.replace_draft(edited));
    assert!(session.is_dirty());
    assert_eq!(session.saved_bytes(), saved);
    assert!(session.snapshot().can_undo);
    assert!(session.snapshot().validation.is_err());
    assert!(session.undo());
    assert!(!session.is_dirty());
    assert_eq!(session.document().source_bytes(), saved);
    assert!(session.redo());
    assert!(session.is_dirty());
    session.mark_applied();
    assert!(!session.is_dirty());
    assert!(!session.undo());
    assert!(!session.redo());
    assert_eq!(session.document().descriptor().translation_scale, 2.0);
}

#[test]
fn draft_branching_discards_only_redo_and_noop_edits_leave_history_alone() {
    let mut session =
        RetargetEditorSession::new(AssetId::new(), "map.acaciadata".into(), document());
    assert!(!session.replace_draft(session.document().clone()));
    assert!(!session.snapshot().can_undo);
    let changed = session
        .document()
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    session.replace_draft(changed);
    session.undo();
    assert!(session.snapshot().can_redo);
    let branch = session
        .document()
        .edited(RetargetMapEdit::TranslationScale(3.0))
        .unwrap();
    session.replace_draft(branch);
    assert!(!session.redo());
    assert!(session.undo());
    assert_eq!(session.document().descriptor().translation_scale, 1.0);
}
