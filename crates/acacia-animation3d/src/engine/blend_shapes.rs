//! Blend-shape requests as Rust scripts and the C ABI make them: what a node
//! needs before one is answered, how a morph target asset without a payload
//! is told apart, and the scripted weight layer both write.

use acacia_core::{AssetState, Entity};
use acacia_ecs::World;

use crate::blend_shapes::BlendShapeError;
use crate::morph::{MorphTargetData, ScriptedMorphWeights};

/// A node a blend-shape call can run on: alive, with a `SkinnedMeshRenderer`
/// and a morph target reference.
pub fn check_node(alive: bool, has_renderer: bool, has_targets: bool) -> Result<(), BlendShapeError> {
    if !alive {
        return Err(BlendShapeError::DeadNode);
    }
    if !has_renderer {
        return Err(BlendShapeError::MissingRenderer);
    }
    if !has_targets {
        return Err(BlendShapeError::MissingTargets);
    }
    Ok(())
}

/// How far the morph target asset of a node has got. A reference that names
/// no asset reads as `Missing`, whatever `state` its empty handle reports.
pub fn load_state(assigned: bool, state: AssetState) -> AssetState {
    if assigned { state } else { AssetState::Missing }
}

/// Why a morph target asset has no payload to read.
///
/// A load still in flight is the ordinary first-frame state, not a failure:
/// a script's `Start` runs before morph synchronisation resolves the handle,
/// so the caller asks again on a later frame.
pub fn unready_error(assigned: bool, state: AssetState) -> BlendShapeError {
    if !assigned {
        return BlendShapeError::UnassignedTargets;
    }
    match state {
        AssetState::NotLoaded | AssetState::Loading => BlendShapeError::TargetsLoading,
        AssetState::Failed => BlendShapeError::TargetsUnreadable,
        AssetState::Missing => BlendShapeError::UncatalogedTargets,
        AssetState::Loaded => BlendShapeError::TargetsWithoutData,
    }
}

/// A weight a blend shape takes: a number from 0 to 1.
pub fn check_weight(weight: f32) -> Result<f32, BlendShapeError> {
    if weight.is_finite() && (0.0..=1.0).contains(&weight) {
        Ok(weight)
    } else {
        Err(BlendShapeError::WeightOutOfRange)
    }
}

/// Refuse a name the loaded asset does not declare.
///
/// While the asset is unresolved (`targets` is `None`) every name passes:
/// scripts pose a mesh from `Start`, frames before the asset lands, and there
/// is nothing to check the name against yet. Once it is loaded, a name that
/// matches no target is a typo and is refused, not stored unseen.
pub fn check_known_shape(targets: Option<&MorphTargetData>, name: &str) -> Result<(), BlendShapeError> {
    match targets {
        Some(targets) if find_shape(targets, name).is_none() => Err(BlendShapeError::UnknownShape),
        _ => Ok(()),
    }
}

/// How many blend shapes `targets` declares.
pub fn shape_count(targets: &MorphTargetData) -> u32 {
    u32::try_from(targets.targets.len()).unwrap_or(u32::MAX)
}

/// The name of the blend shape at `index`, or `None` past the last one.
pub fn shape_name(targets: &MorphTargetData, index: u32) -> Option<&str> {
    let target = targets.targets.get(usize::try_from(index).ok()?)?;
    Some(target.name.as_str())
}

/// The index of the blend shape named `name`, or `None` when no target has
/// the name.
pub fn find_shape(targets: &MorphTargetData, name: &str) -> Option<u32> {
    let index = targets.targets.iter().position(|target| target.name == name)?;
    u32::try_from(index).ok()
}

/// The name of the blend shape a weight call addresses by `index`.
pub fn check_shape_index(targets: &MorphTargetData, index: u32) -> Result<&str, BlendShapeError> {
    shape_name(targets, index).ok_or(BlendShapeError::IndexOutOfRange)
}

/// The weight the scripted layer holds for `name`: zero for a name no script
/// has set, and for every name of a node without the layer.
pub fn scripted_weight(weights: Option<&ScriptedMorphWeights>, name: &str) -> f32 {
    weights.and_then(|weights| weights.get_weight(name)).unwrap_or(0.0)
}

/// Store `weight` for `name` in the scripted layer of `entity`, adding the
/// layer when this is the first weight a script sets on the node. A dead
/// node takes nothing.
///
/// The scripted layer is not `MorphWeights`: animation clears and refills
/// that component every frame for any node it drives, so a weight written
/// there would never reach the renderer.
pub fn write_scripted_weight(world: &mut World, entity: Entity, name: &str, weight: f32) {
    if !world.is_alive(entity) {
        return;
    }
    if let Some(mut weights) = world.get_component_mut::<ScriptedMorphWeights>(entity) {
        weights.set_weight(name, weight);
        return;
    }
    let mut weights = ScriptedMorphWeights::default();
    weights.set_weight(name, weight);
    world.add_component(entity, weights);
}

/// Drop every weight scripts have set, so animation alone drives the node.
pub fn clear_scripted_weights(weights: &mut ScriptedMorphWeights) {
    weights.weights.clear();
}

#[cfg(test)]
#[path = "../tests/engine/blend_shapes.rs"]
mod tests;
