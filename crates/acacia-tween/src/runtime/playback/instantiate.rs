use acacia_ecs::world::World;

use crate::{bindings::TweenBindings, clip::ClipContent, error::TweenError};

use super::{Node, NodeContent, ResolvedTarget};

#[inline(always)]
pub(super) fn instantiate_node(
    world: &World,
    template: &crate::runtime::definition::PreparedNode,
    bindings: &TweenBindings,
    preview: bool,
) -> Result<Node, TweenError> {
    let content = match &template.content {
        ClipContent::To {
            target,
            kind,
            from,
            to,
            effect,
            ..
        } => {
            let target = ResolvedTarget::new(world, bindings.target(target, *kind)?, *kind)?;
            if effect.is_none()
                && (!target.accepts(*to) || from.is_some_and(|value| !target.accepts(value)))
            {
                return Err(TweenError::InvalidValue);
            }
            target
                .validate(world)
                .map_err(|_| TweenError::MissingBinding)?;
            let restore_target = (matches!(&target.binding, crate::target::TargetBinding::Channels { mask, .. } if mask.count_ones() > 1)
                || target.has_adapter())
            .then(|| target.restoration_target(world).map(Box::new))
            .transpose()?;
            // Claiming a leaf captures its baseline, and validating read this
            // target already. Only previews start out active and need one now.
            let baseline = if preview || restore_target.is_some() {
                restore_target
                    .as_deref()
                    .unwrap_or(&target)
                    .read(world)
                    .map_err(|_| TweenError::MissingBinding)?
            } else {
                *to
            };
            NodeContent::Leaf {
                target,
                restore_target,
                baseline,
                from: *from,
                to: *to,
                effect: *effect,
            }
        }
        ClipContent::Delay(_) => NodeContent::Delay,
        ClipContent::Callback(_) if preview => NodeContent::Delay,
        ClipContent::Callback(callback) => NodeContent::Callback(bindings.callback(callback)?),
        ClipContent::Sequence { .. } => NodeContent::Sequence,
    };
    Ok(Node {
        parent: template.parent,
        activated: preview,
        owned: preview,
        write_enabled: preview,
        end_candidate: false,
        at: template.at,
        settings: template.settings.clone(),
        duration: template.duration,
        first_start: 0., // Rebuilt from the prepared hierarchy below.
        content,
        children: template.children.clone(),
        has_callbacks: !preview && template.has_callbacks,
        subtree_end: template.subtree_end,
        offsets: Vec::new(),
        warp: template.warp.clone(),
        owned_entries: Default::default(),
    })
}
