use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_node(
    node: &crate::graph::ast::AstNode,
    out: u8,
    slot_map: &HashMap<NodeId, u8>,
    input_map: &HashMap<(NodeId, String), NodeId>,
    layout: &ParameterLayout,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<GraphNode, CompileError> {
    let id = node.id;

    match node.node_type.as_str() {
        "PlayClip" => {
            let clip_id = node.clip_ref.unwrap_or_default();
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }

            let speed_param =
                get_prop_opt(node, "speed_param").and_then(|name| layout.float_index(name));

            let cursor_off = *state_offset;
            *state_offset += 4; // f32 cursor

            Ok(GraphNode::SampleClip {
                clip_id,
                cursor_offset: cursor_off,
                speed_param,
                out,
            })
        }

        "Blend" => {
            let a = resolve_input(id, "a", input_map, slot_map)?;
            let b = resolve_input(id, "b", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::Blend {
                a,
                b,
                alpha_param,
                out,
            })
        }

        "AdditiveBlend" => {
            let base = resolve_input(id, "base", input_map, slot_map)?;
            let additive = resolve_input(id, "additive", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::AdditiveBlend {
                base,
                additive,
                alpha_param,
                out,
            })
        }

        "LayerBlend" => {
            let base = resolve_input(id, "base", input_map, slot_map)?;
            let overlay = resolve_input(id, "overlay", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;
            let mask = parse_bone_mask(node, "mask_weights")?;

            Ok(GraphNode::LayerBlend {
                base,
                overlay,
                mask,
                alpha_param,
                out,
            })
        }

        "Select" => {
            let param_name = get_prop(node, "condition_param")?;
            let condition_param = resolve_int_param(layout, param_name)?;

            // Branches are connected as "branch_0", "branch_1", etc.
            let mut branches = Vec::new();
            let mut i = 0;
            loop {
                let port = format!("branch_{i}");
                match resolve_input_opt(id, &port, input_map, slot_map) {
                    Some(slot) => branches.push(slot),
                    None => break,
                }
                i += 1;
            }

            Ok(GraphNode::Select {
                condition_param,
                branches,
                out,
            })
        }

        "Mirror" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let mirror_map_id = node.clip_ref.unwrap_or_default();

            Ok(GraphNode::Mirror {
                input,
                mirror_map_id,
                out,
            })
        }

        "Inertialize" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let duration = get_prop_f32(node, "duration").unwrap_or(0.25);

            let so = *state_offset;
            *state_offset += 64; // inertialization state (velocity, offset, etc.)

            Ok(GraphNode::Inertialize {
                input,
                duration,
                state_offset: so,
                out,
            })
        }

        "IKTwoBone" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let pole_param_name = get_prop(node, "pole_param")?;
            let blend_param_name = get_prop(node, "blend_weight")?;

            Ok(GraphNode::IKTwoBone {
                input,
                config: TwoBoneIKConfig {
                    root_bone: get_prop_u16(node, "root_bone")?,
                    mid_bone: get_prop_u16(node, "mid_bone")?,
                    tip_bone: get_prop_u16(node, "tip_bone")?,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    pole_param: resolve_vec3_param(layout, pole_param_name)?,
                    blend_weight: resolve_float_param(layout, blend_param_name)?,
                },
                out,
            })
        }

        "MontageSlot" => {
            let source = resolve_input(id, "source", input_map, slot_map)?;
            let slot_name = get_prop(node, "slot_name").unwrap_or("Default").to_string();
            let mask = parse_bone_mask(node, "mask_weights")?;

            Ok(GraphNode::MontageSlot {
                slot_name,
                source,
                out,
                mask,
            })
        }

        "Output" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            Ok(GraphNode::Output { input })
        }

        "LookAt" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let bone_chain = parse_u16_list(node, "bone_chain")?;
            let mut chain_weights = parse_f32_list(node, "chain_weights")?;
            if chain_weights.is_empty() && !bone_chain.is_empty() {
                chain_weights.resize(bone_chain.len(), 1.0);
            }

            Ok(GraphNode::LookAt {
                input,
                config: LookAtConfig {
                    bone_chain,
                    chain_weights,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    clamp_horizontal: get_prop_f32(node, "clamp_horizontal").unwrap_or(90.0),
                    clamp_vertical: get_prop_f32(node, "clamp_vertical").unwrap_or(60.0),
                    speed: get_prop_f32(node, "speed").unwrap_or(10.0),
                },
                out,
            })
        }

        "FootPlacement" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let so = *state_offset;
            *state_offset += 32; // foot placement state

            Ok(GraphNode::FootPlacement {
                input,
                config: FootPlacementConfig {
                    left_foot_bone: get_prop_u16(node, "left_foot_bone").unwrap_or(0),
                    right_foot_bone: get_prop_u16(node, "right_foot_bone").unwrap_or(0),
                    left_ik_chain: parse_chain3(node, "left_ik_chain").unwrap_or([0; 3]),
                    right_ik_chain: parse_chain3(node, "right_ik_chain").unwrap_or([0; 3]),
                    hip_bone: get_prop_u16(node, "hip_bone").unwrap_or(0),
                    raycast_height: get_prop_f32(node, "raycast_height").unwrap_or(1.5),
                    raycast_distance: get_prop_f32(node, "raycast_distance").unwrap_or(2.0),
                    foot_offset: get_prop_f32(node, "foot_offset").unwrap_or(0.05),
                    hip_adjustment_speed: get_prop_f32(node, "hip_adjustment_speed").unwrap_or(5.0),
                    max_correction: get_prop_f32(node, "max_correction").unwrap_or(0.5),
                },
                state_offset: so,
                out,
            })
        }

        "FullBodyIK" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let root_behavior =
                parse_fbik_root_behavior(get_prop_opt(node, "root_behavior").unwrap_or("PrePull"))
                    .map_err(|reason| invalid_prop(node, "root_behavior", reason))?;

            Ok(GraphNode::FullBodyIK {
                input,
                config: FullBodyIKConfig {
                    effectors: parse_fbik_effectors(node, layout)?,
                    bone_settings: Vec::new(),
                    solver: FBIKSolverSettings {
                        iterations: get_prop_opt(node, "iterations")
                            .and_then(|value| value.parse::<u8>().ok())
                            .unwrap_or(8),
                        mass_multiplier: get_prop_f32(node, "mass_multiplier").unwrap_or(1.0),
                        allow_stretch: get_prop_opt(node, "allow_stretch")
                            .and_then(|value| value.parse::<bool>().ok())
                            .unwrap_or(false),
                        max_angle: get_prop_f32(node, "max_angle").unwrap_or(45.0),
                        over_relaxation: get_prop_f32(node, "over_relaxation").unwrap_or(1.3),
                        root_behavior,
                    },
                },
                out,
            })
        }

        "IKChain" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let blend_param_name = get_prop(node, "blend_weight")?;
            let solver = parse_chain_ik_solver(get_prop_opt(node, "solver").unwrap_or("FABRIK"))
                .map_err(|reason| invalid_prop(node, "solver", reason))?;

            Ok(GraphNode::IKChain {
                input,
                config: ChainIKConfig {
                    bone_chain: parse_u16_list(node, "bone_chain")?,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    pole_param: get_prop_opt(node, "pole_param")
                        .and_then(|name| layout.vec3_index(name)),
                    blend_weight: resolve_float_param(layout, blend_param_name)?,
                    max_iterations: get_prop_opt(node, "max_iterations")
                        .and_then(|value| value.parse::<u8>().ok())
                        .unwrap_or(10),
                    convergence_threshold: get_prop_f32(node, "convergence_threshold")
                        .unwrap_or(0.001),
                    solver,
                },
                out,
            })
        }

        "BlendSpace1D" => {
            let param_name = get_prop(node, "param")?;
            let param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::BlendSpace1D {
                entries: parse_blend_entries_1d(node, "entries", state_offset, clip_refs)?,
                param,
                sync: None,
                out,
            })
        }

        "BlendSpace2D" => {
            let param_x_name = get_prop(node, "param_x")?;
            let param_y_name = get_prop(node, "param_y")?;
            let param_x = resolve_float_param(layout, param_x_name)?;
            let param_y = resolve_float_param(layout, param_y_name)?;

            Ok(GraphNode::BlendSpace2D {
                entries: parse_blend_entries_2d(node, "entries", state_offset, clip_refs)?,
                param_x,
                param_y,
                sync: None,
                out,
            })
        }

        "StateMachine" => {
            let so = *state_offset;
            *state_offset += STATE_MACHINE_STATE_BYTES;

            Ok(GraphNode::StateMachine {
                states: parse_state_machine_states(node)?,
                transitions: parse_state_machine_transitions(node, layout)?,
                state_offset: so,
                out,
            })
        }

        "MotionMatch" => {
            let db_id = node.clip_ref.unwrap_or_default();
            let so = *state_offset;
            *state_offset += 16; // motion match state

            Ok(GraphNode::MotionMatch {
                db_id,
                config: MotionMatchConfig {
                    pose_weight: get_prop_f32(node, "pose_weight").unwrap_or(1.0),
                    trajectory_weight: get_prop_f32(node, "trajectory_weight").unwrap_or(1.0),
                    query_rate: 1,
                    inertialize_duration: get_prop_f32(node, "inertialize_duration")
                        .unwrap_or(0.15),
                    change_threshold: get_prop_f32(node, "change_threshold").unwrap_or(0.1),
                    async_queries: false,
                },
                state_offset: so,
                out,
            })
        }

        other => Err(CompileError::UnknownNodeType(other.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
