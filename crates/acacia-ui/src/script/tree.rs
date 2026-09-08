use crate::MountedUiInstance;
use acacia_ui_api::{UiCommandError, UiCommandTreeKey, UiCommandTreeKeyFlag};

pub(super) fn expanded(
    state: &MountedUiInstance,
    args: UiCommandTreeKey,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    crate::presentation_tree_expanded(state, args.element, &key)
}

pub(super) fn set_expanded(
    state: &mut MountedUiInstance,
    args: UiCommandTreeKeyFlag,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let key = super::value::selection_key(args.key, arena)?;
    crate::set_presentation_tree_expanded(state, args.element, &key, args.expanded.get())
}
