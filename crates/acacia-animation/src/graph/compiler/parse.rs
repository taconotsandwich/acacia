use super::*;

pub(super) fn parse_blend_entries_1d(
    node: &crate::graph::ast::AstNode,
    property: &str,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<Vec<BlendEntry1D>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (position, clip_id) = entry
                .split_once(':')
                .ok_or_else(|| invalid_prop(node, property, "entry must be position:asset_id"))?;
            let position = position.trim().parse::<f32>().map_err(|_| {
                invalid_prop(node, property, format!("invalid position '{position}'"))
            })?;
            let clip_id = parse_asset_id(node, property, clip_id)?;
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }
            let cursor_offset = *state_offset;
            *state_offset += 4;
            Ok(BlendEntry1D {
                position,
                clip_id,
                cursor_offset,
            })
        })
        .collect()
}

pub(super) fn parse_blend_entries_2d(
    node: &crate::graph::ast::AstNode,
    property: &str,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<Vec<BlendEntry2D>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (position, clip_id) = entry
                .split_once(':')
                .ok_or_else(|| invalid_prop(node, property, "entry must be x,y:asset_id"))?;
            let coords: Vec<f32> = position
                .split(',')
                .map(|part| {
                    part.trim().parse::<f32>().map_err(|_| {
                        invalid_prop(node, property, format!("invalid coordinate '{part}'"))
                    })
                })
                .collect::<Result<_, _>>()?;
            if coords.len() != 2 {
                return Err(invalid_prop(node, property, "entry position must have x,y"));
            }
            let clip_id = parse_asset_id(node, property, clip_id)?;
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }
            let cursor_offset = *state_offset;
            *state_offset += 4;
            Ok(BlendEntry2D {
                position: [coords[0], coords[1]],
                clip_id,
                cursor_offset,
            })
        })
        .collect()
}

pub(super) fn parse_fbik_effectors(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
) -> Result<Vec<FBIKEffector>, CompileError> {
    let Some(raw) = get_prop_opt(node, "effectors") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split(':').map(str::trim).collect();
            if parts.len() != 7 {
                return Err(invalid_prop(
                    node,
                    "effectors",
                    "entry must be bone:target_pos_param:target_rot_param:position_alpha:rotation_alpha:strength:chain_depth",
                ));
            }
            Ok(FBIKEffector {
                bone_index: parts[0]
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid bone index"))?,
                target_position_param: resolve_vec3_param(layout, parts[1])?,
                target_rotation_param: resolve_vec3_param(layout, parts[2])?,
                position_alpha: parts[3]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid position alpha"))?,
                rotation_alpha: parts[4]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid rotation alpha"))?,
                strength: parts[5]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid strength"))?,
                chain_depth: parts[6]
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid chain depth"))?,
            })
        })
        .collect()
}

pub(super) fn parse_state_machine_states(
    node: &crate::graph::ast::AstNode,
) -> Result<Vec<State>, CompileError> {
    let Some(raw) = get_prop_opt(node, "states") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split(':').map(str::trim).collect();
            if parts.len() < 2 || parts.len() > 3 {
                return Err(invalid_prop(
                    node,
                    "states",
                    "entry must be name:start..end[:tag|tag]",
                ));
            }
            let (start, end) = parts[1]
                .split_once("..")
                .ok_or_else(|| invalid_prop(node, "states", "state range must be start..end"))?;
            let start = start
                .parse::<u16>()
                .map_err(|_| invalid_prop(node, "states", "invalid range start"))?;
            let end = end
                .parse::<u16>()
                .map_err(|_| invalid_prop(node, "states", "invalid range end"))?;
            if start >= end {
                return Err(invalid_prop(
                    node,
                    "states",
                    "state range must not be empty",
                ));
            }
            let tags = parts
                .get(2)
                .map(|tags| {
                    tags.split('|')
                        .filter(|tag| !tag.trim().is_empty())
                        .map(|tag| tag.trim().to_string())
                        .collect()
                })
                .unwrap_or_default();
            Ok(State {
                name: parts[0].to_string(),
                sub_graph_range: start..end,
                tags,
            })
        })
        .collect()
}

pub(super) fn parse_compare_op(op: &str) -> Result<CompareOp, String> {
    match op {
        ">" => Ok(CompareOp::Greater),
        "<" => Ok(CompareOp::Less),
        ">=" => Ok(CompareOp::GreaterEqual),
        "<=" => Ok(CompareOp::LessEqual),
        "==" => Ok(CompareOp::Equal),
        "!=" => Ok(CompareOp::NotEqual),
        other => Err(format!("unknown compare op '{other}'")),
    }
}

pub(super) fn parse_transition_condition(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
    raw: &str,
) -> Result<TransitionCondition, CompileError> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    match parts.as_slice() {
        ["clip_ended"] => Ok(TransitionCondition::ClipEnded),
        ["trigger", name] => Ok(TransitionCondition::Trigger {
            index: layout
                .trigger_index(name)
                .ok_or_else(|| CompileError::UnknownParameter((*name).to_string()))?,
        }),
        ["bool", name, expected] => Ok(TransitionCondition::BoolParam {
            index: layout
                .bool_index(name)
                .ok_or_else(|| CompileError::UnknownParameter((*name).to_string()))?,
            expected: expected
                .parse::<bool>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid bool expected value"))?,
        }),
        ["float", name, op, threshold] => Ok(TransitionCondition::FloatCompare {
            index: resolve_float_param(layout, name)?,
            op: parse_compare_op(op).map_err(|err| invalid_prop(node, "transitions", err))?,
            threshold: threshold
                .parse::<f32>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid float threshold"))?,
        }),
        ["int", name, op, threshold] => Ok(TransitionCondition::IntCompare {
            index: resolve_int_param(layout, name)?,
            op: parse_compare_op(op).map_err(|err| invalid_prop(node, "transitions", err))?,
            threshold: threshold
                .parse::<i32>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid int threshold"))?,
        }),
        _ => Err(invalid_prop(
            node,
            "transitions",
            "condition must be clip_ended, trigger:name, bool:name:value, float:name:op:value, or int:name:op:value",
        )),
    }
}

pub(super) fn parse_fbik_root_behavior(value: &str) -> Result<FBIKRootBehavior, String> {
    match value {
        "PrePull" => Ok(FBIKRootBehavior::PrePull),
        "Pinned" => Ok(FBIKRootBehavior::Pinned),
        "Free" => Ok(FBIKRootBehavior::Free),
        other => Err(format!("expected PrePull, Pinned, or Free, got '{other}'")),
    }
}

pub(super) fn parse_chain_ik_solver(value: &str) -> Result<ChainIKSolver, String> {
    match value {
        "CCD" => Ok(ChainIKSolver::CCD),
        "FABRIK" => Ok(ChainIKSolver::FABRIK),
        other => Err(format!("expected CCD or FABRIK, got '{other}'")),
    }
}

pub(super) fn parse_state_machine_transitions(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
) -> Result<Vec<Transition>, CompileError> {
    let Some(raw) = get_prop_opt(node, "transitions") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split('|').map(str::trim).collect();
            if parts.len() != 5 {
                return Err(invalid_prop(
                    node,
                    "transitions",
                    "entry must be source>target|condition|duration|priority|interruptible",
                ));
            }
            let (source, target) = parts[0].split_once('>').ok_or_else(|| {
                invalid_prop(
                    node,
                    "transitions",
                    "transition endpoint must be source>target",
                )
            })?;
            let source =
                if source == "any" {
                    TransitionSource::Any
                } else {
                    TransitionSource::State(source.parse::<u16>().map_err(|_| {
                        invalid_prop(node, "transitions", "invalid source state index")
                    })?)
                };
            Ok(Transition {
                source,
                target: target
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid target state index"))?,
                condition: parse_transition_condition(node, layout, parts[1])?,
                duration: parts[2]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid duration"))?,
                priority: parts[3]
                    .parse::<i16>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid priority"))?,
                interruptible: parts[4]
                    .parse::<bool>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid interruptible flag"))?,
            })
        })
        .collect()
}
