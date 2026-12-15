use acacia_ui_api::{UiCommandError, UiCommandTreeKey, UiCommandTreeKeyFlag};
use acacia_ui_mount::MountedUIInstance;

pub(super) fn expanded(
    state: &MountedUIInstance,
    args: UiCommandTreeKey,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    acacia_ui_mount::presentation_tree_expanded(state, args.element, &key)
}

pub(super) fn set_expanded(
    state: &mut MountedUIInstance,
    args: UiCommandTreeKeyFlag,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    acacia_ui_mount::set_presentation_tree_expanded(state, args.element, &key, args.expanded.get())
}
