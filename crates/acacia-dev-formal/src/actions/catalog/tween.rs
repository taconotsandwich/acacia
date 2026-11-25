use super::super::{ActionSpec, CaseKind, action};

pub(super) const ACTIONS: &[ActionSpec] = &[
    action(
        "action.tween.compose-and-control-native-playback",
        "tween",
        "compose and control native playback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "action.tween.keep-prepared-playback-allocation-free",
        "tween",
        "keep prepared playback allocation free",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "action.tween.execute-the-required-native-managed-bridge",
        "tween",
        "execute the required native managed bridge",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
];
