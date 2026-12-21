use acacia_ecs::World;
use acacia_events::u64_to_entity;
use acacia_ui_api::{UICommandError, UICommandTreeKey, UICommandTreeKeyFlag};
use acacia_ui_mount::MountedUIInstance;

pub(super) fn expanded(
    world: &World,
    state: &MountedUIInstance,
    args: UICommandTreeKey,
    arena: &[u8],
) -> Result<bool, UICommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    acacia_ui_mount::presentation_tree_expanded(world, state, u64_to_entity(args.element), &key)
}

pub(super) fn set_expanded(
    world: &mut World,
    state: &mut MountedUIInstance,
    args: UICommandTreeKeyFlag,
    arena: &[u8],
) -> Result<bool, UICommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    acacia_ui_mount::set_presentation_tree_expanded(
        world,
        state,
        u64_to_entity(args.element),
        &key,
        args.expanded.get(),
    )
}
