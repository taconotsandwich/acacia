//! The blend-shape calls of a Rust script. Each runs the rules of
//! `engine::blend_shapes`, which the C ABI exports behind the C#
//! `SkinnedMeshRenderer` blend-shape members run too, and reaches the world
//! only through the script context and asset handles.
//!
//! A declared script declares `call_read(BlendShapes)` to call the functions
//! that take `&ScriptCtx`, and `call_write(BlendShapes)` to call those that
//! take `&mut ScriptCtx` too: [`CallAccess`] says what they reach.

use acacia_core::{AssetId, AssetRef, AssetState, Entity};
use acacia_render3d::SkinnedMeshRenderer;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, Assets, ScriptCtx};
use acacia_script_host::registry::records::{CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, LayoutClaim};

use super::BlendShapeError;
use crate::engine::blend_shapes;
use crate::morph::{MorphTargetData, MorphTargetRef, ScriptedMorphWeights};

/// The blend shapes of the skinned mesh on a node: what its morph target
/// asset declares, and the weights scripts set over what animation plays.
///
/// A weight is a number from 0 (the target is off) to 1 (the whole target).
/// Weights can be set before the morph target asset has loaded: they are
/// kept and applied once it has.
pub struct BlendShapes(());

impl CallAccess for BlendShapes {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<SkinnedMeshRenderer>("SkinnedMeshRenderer", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<MorphTargetRef>("MorphTargetRef", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<ScriptedMorphWeights>("ScriptedMorphWeights", CLAIM_AXIS_COMPONENT_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<ScriptedMorphWeights>(
        "ScriptedMorphWeights",
        CLAIM_AXIS_COMPONENT_WRITE,
    )];
}

impl BlendShapes {
    /// How many blend shapes the mesh of `entity` has.
    pub fn count(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<u32, BlendShapeError> {
        Targets::of(ctx, entity)?.read(blend_shapes::shape_count)
    }

    /// How far the morph target asset of `entity` has loaded. A node whose
    /// reference names no asset reads as `Missing`.
    pub fn state(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<AssetState, BlendShapeError> {
        Ok(Targets::of(ctx, entity)?.state())
    }

    /// Whether the morph target asset of `entity` has loaded.
    pub fn is_ready(ctx: &ScriptCtx<'_>, entity: Entity) -> bool {
        Self::state(ctx, entity) == Ok(AssetState::Loaded)
    }

    /// The name of the blend shape at `index`, or `None` past the last one.
    pub fn name(ctx: &ScriptCtx<'_>, entity: Entity, index: u32) -> Result<Option<String>, BlendShapeError> {
        Targets::of(ctx, entity)?.read(|targets| blend_shapes::shape_name(targets, index).map(str::to_owned))
    }

    /// The index of the blend shape named `name`, or `None` when the mesh
    /// has none of that name.
    pub fn find(ctx: &ScriptCtx<'_>, entity: Entity, name: &str) -> Result<Option<u32>, BlendShapeError> {
        Targets::of(ctx, entity)?.read(|targets| blend_shapes::find_shape(targets, name))
    }

    /// Set the weight of the blend shape named `name`, over whatever
    /// animation plays on it.
    ///
    /// Before the morph target asset has loaded, every name is taken; once
    /// it has, a name the mesh lacks is refused. The first weight set on a
    /// node lands with the commands of the running callback, and reads as
    /// set from then on.
    pub fn set_weight(ctx: &mut ScriptCtx<'_>, entity: Entity, name: &str, weight: f32) -> Result<(), BlendShapeError> {
        let targets = Targets::of(ctx, entity)?;
        let weight = blend_shapes::check_weight(weight)?;
        targets.check_known_shape(name)?;
        drop(targets);
        store_weight(ctx, entity, name, weight);
        Ok(())
    }

    /// The weight scripts set for the blend shape named `name`: zero for one
    /// no script has set.
    pub fn weight(ctx: &ScriptCtx<'_>, entity: Entity, name: &str) -> Result<f32, BlendShapeError> {
        Targets::of(ctx, entity)?.check_known_shape(name)?;
        Ok(blend_shapes::scripted_weight(
            ctx.get_on::<ScriptedMorphWeights>(entity).as_deref(),
            name,
        ))
    }

    /// [`Self::set_weight`] for the blend shape at `index`. The morph target
    /// asset must have loaded, since the index is read from it.
    pub fn set_weight_index(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        index: u32,
        weight: f32,
    ) -> Result<(), BlendShapeError> {
        let name = shape_at(ctx, entity, index)?;
        let weight = blend_shapes::check_weight(weight)?;
        store_weight(ctx, entity, &name, weight);
        Ok(())
    }

    /// [`Self::weight`] for the blend shape at `index`. The morph target
    /// asset must have loaded, since the index is read from it.
    pub fn weight_index(ctx: &ScriptCtx<'_>, entity: Entity, index: u32) -> Result<f32, BlendShapeError> {
        let name = shape_at(ctx, entity, index)?;
        Ok(blend_shapes::scripted_weight(
            ctx.get_on::<ScriptedMorphWeights>(entity).as_deref(),
            &name,
        ))
    }

    /// Drop every weight scripts set on `entity`, so animation alone drives
    /// its blend shapes.
    pub fn clear_weights(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), BlendShapeError> {
        Targets::of(ctx, entity)?;
        if let Some(weights) = ctx.get_on_mut::<ScriptedMorphWeights>(entity) {
            blend_shapes::clear_scripted_weights(weights);
        }
        Ok(())
    }
}

/// The morph target asset of a node that passed [`blend_shapes::check_node`],
/// through the host's asset table: a script reads the loader handle's id,
/// never its payload. Asking for it starts the load.
struct Targets {
    assigned: bool,
    asset: Option<AssetHandle<MorphTargetData>>,
}

impl Targets {
    fn of(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Self, BlendShapeError> {
        let id = ctx.get_on::<MorphTargetRef>(entity).map(|targets| targets.morphs.id());
        blend_shapes::check_node(
            ctx.is_alive(entity),
            ctx.get_on::<SkinnedMeshRenderer>(entity).is_some(),
            id.is_some(),
        )?;
        let id = id.unwrap_or(AssetId::NIL);
        Ok(Self {
            assigned: id != AssetId::NIL,
            asset: Assets::load(ctx, AssetRef::new(id)).ok(),
        })
    }

    /// How far the asset has loaded. One the host cannot load is `Missing`.
    fn state(&self) -> AssetState {
        let state = self.asset.as_ref().map_or(AssetState::Missing, AssetHandle::state);
        blend_shapes::load_state(self.assigned, state)
    }

    /// Read the loaded asset, or say why it cannot be read.
    fn read<R>(&self, read: impl FnOnce(&MorphTargetData) -> R) -> Result<R, BlendShapeError> {
        self.asset
            .as_ref()
            .and_then(|asset| asset.asset(read).ok())
            .ok_or_else(|| blend_shapes::unready_error(self.assigned, self.state()))
    }

    /// [`blend_shapes::check_known_shape`] against the asset, loaded or not.
    fn check_known_shape(&self, name: &str) -> Result<(), BlendShapeError> {
        self.asset
            .as_ref()
            .and_then(|asset| {
                asset
                    .asset(|targets| blend_shapes::check_known_shape(Some(targets), name))
                    .ok()
            })
            .unwrap_or(Ok(()))
    }
}

/// The name of the blend shape at `index` of the loaded asset of `entity`.
fn shape_at(ctx: &ScriptCtx<'_>, entity: Entity, index: u32) -> Result<String, BlendShapeError> {
    Targets::of(ctx, entity)?.read(|targets| blend_shapes::check_shape_index(targets, index).map(str::to_owned))?
}

/// Write a checked weight to the scripted layer of `entity`: in place when
/// the node has the layer, else by a world command that adds it.
fn store_weight(ctx: &mut ScriptCtx<'_>, entity: Entity, name: &str, weight: f32) {
    if let Some(weights) = ctx.get_on_mut::<ScriptedMorphWeights>(entity) {
        weights.set_weight(name, weight);
        return;
    }
    let name = name.to_owned();
    acacia_script_host::engine::push_world_command(
        ctx,
        Box::new(move |world| blend_shapes::write_scripted_weight(world, entity, &name, weight)),
    );
}

#[cfg(test)]
#[path = "../tests/blend_shapes/script_world.rs"]
mod tests;
