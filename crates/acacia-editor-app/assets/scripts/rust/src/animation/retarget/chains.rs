//! A retarget map's chain rows: a run of source bones driving a run of target
//! bones, with an optional goal for the last one to reach.

use std::collections::BTreeMap;

use acacia_animation3d_editor::{
    presentation::retarget::bone_label,
    retarget_authoring::{
        BonePath, RetargetChain, RetargetChainMapping, RetargetEditorSnapshot, RetargetGoal,
        RetargetGoalSpace, RetargetMapEdit, RetargetTranslation,
    },
};
use acacia_ui::script::UiCollectionRow;

use super::number;

const WEIGHT: &str = "retarget-goal-weight";

pub(super) fn owns(id: &str) -> bool {
    id == WEIGHT || id.starts_with("retarget-chain-")
}

/// A new row, its bones still to choose.
pub(super) fn unset() -> RetargetChainMapping {
    let chain = || RetargetChain {
        root: BonePath(Vec::new()),
        tip: BonePath(Vec::new()),
    };
    RetargetChainMapping {
        source: chain(),
        target: chain(),
        optional: false,
        translation: RetargetTranslation::RestPose,
        relative_scale: false,
        goal: None,
    }
}

pub(super) fn rows(
    view: &RetargetEditorSnapshot,
    drafts: &BTreeMap<String, (String, String)>,
) -> Vec<UiCollectionRow> {
    let source = view.source_skeleton.as_ref();
    let target = view.target_skeleton.as_ref();
    let rows = view.descriptor.chains.iter().enumerate();
    rows.map(|(index, chain)| {
        let weight = drafts.get(&format!("{WEIGHT}\n{index}")).map_or_else(
            || chain.goal.map_or(0.0, |goal| goal.weight).to_string(),
            |draft| draft.0.clone(),
        );
        UiCollectionRow::new(index.to_string())
            .text("source-root", bone_label(source, &chain.source.root.0).0)
            .text("source-tip", bone_label(source, &chain.source.tip.0).0)
            .text("target-root", bone_label(target, &chain.target.root.0).0)
            .text("target-tip", bone_label(target, &chain.target.tip.0).0)
            .text(
                "optional",
                if chain.optional {
                    "Optional: yes"
                } else {
                    "Optional: no"
                },
            )
            .text(
                "translation",
                if chain.translation == RetargetTranslation::ScaledDelta {
                    "Translation: delta"
                } else {
                    "Translation: rest"
                },
            )
            .text(
                "scale",
                if chain.relative_scale {
                    "Scale: relative"
                } else {
                    "Scale: rest"
                },
            )
            .text(
                "goal",
                match chain.goal.map(|goal| goal.space) {
                    None => "Goal: none",
                    Some(RetargetGoalSpace::Model) => "Goal: model",
                    Some(RetargetGoalSpace::ChainRoot) => "Goal: chain root",
                },
            )
            .flag("has-goal", chain.goal.is_some())
            .text("weight", weight)
    })
    .collect()
}

pub(super) fn edit(
    view: &RetargetEditorSnapshot,
    id: &str,
    index: usize,
    value: &str,
) -> Result<RetargetMapEdit, String> {
    let mut chain = view
        .descriptor
        .chains
        .get(index)
        .cloned()
        .ok_or("Chain no longer exists.")?;
    match id {
        "retarget-chain-remove" => return Ok(RetargetMapEdit::RemoveChain { index }),
        "retarget-chain-optional" => chain.optional = !chain.optional,
        "retarget-chain-translation" => {
            chain.translation = if chain.translation == RetargetTranslation::ScaledDelta {
                RetargetTranslation::RestPose
            } else {
                RetargetTranslation::ScaledDelta
            }
        }
        "retarget-chain-relative-scale" => chain.relative_scale = !chain.relative_scale,
        "retarget-chain-goal" => {
            chain.goal = match chain.goal {
                None => Some(RetargetGoal {
                    space: RetargetGoalSpace::Model,
                    weight: 1.0,
                }),
                Some(RetargetGoal {
                    space: RetargetGoalSpace::Model,
                    weight,
                }) => Some(RetargetGoal {
                    space: RetargetGoalSpace::ChainRoot,
                    weight,
                }),
                Some(_) => None,
            }
        }
        WEIGHT => {
            chain.goal.as_mut().ok_or("This chain has no goal.")?.weight = number(value)?;
        }
        _ => return Err("Unknown retarget action.".into()),
    }
    Ok(RetargetMapEdit::SetChain {
        index,
        mapping: chain,
    })
}
