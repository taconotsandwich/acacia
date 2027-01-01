#![forbid(unsafe_code)]

pub mod action_events;
pub mod canvas;
pub mod canvas_state;
pub mod components;
pub mod containers;
pub mod dom;
pub mod ecs_dom;
pub mod element_image;
pub mod engine;
pub mod extension;
pub mod geometry_cache;
pub mod inspection;
mod integer_scale;
mod media_preferences;
pub mod motion;
pub mod mounted;
pub mod packages;
pub mod popup;
pub mod presentation;
pub mod semantics;
pub mod snapshot;
pub mod systems;
pub mod text_edit_queue;
pub use acacia_core::ClockId;
pub use text_edit_queue::{UITextEditCommand, UITextEditQueue};

pub use acacia_ui_api::{
    DomRect, UIActionCommand, UIActionId, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionScroll,
    UIBindingId, UICollectionFieldId, UICollectionId, UICommandError, UIDrawKind, UIElementRect, UIEventId, UIEventKey,
    UIEventPhase, UIFillRule, UIFocusDirection, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId,
    UIPointerType, UIPresentationHit, UIPropertyId, UIPropertyValueKind, UIScrollAlignment, UISelectionMode, UIStateId,
    UITextRange, UIValue,
};
use acacia_ui_core::css_loader;
pub use acacia_ui_core::{
    CascadingStyleSheets, CssLoader, DomNode, DomNodeKind, DomTree, PseudoState, UIBindingKind, UIBindingTarget,
    UINodeDocument,
};
pub use acacia_ui_style::{
    ColorScheme, HoverKind, MediaEnvironment, PointerPrecision, custom_state_id, custom_state_name, intern_custom_state,
};
pub use action_events::{
    UI_ACTION_FRAME_ARENA_BYTES, UI_RETAINED_ACTION_FRAMES, UIActionQueueExt, UIActionRecord, UIActionSink,
    UIActionSource,
};
pub use canvas::{
    CanvasFrameMode, CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount, UICanvasMountRefusal,
    UIWorldPlacement, register_canvas_components, set_canvas_mount,
};
pub use canvas_state::{UIDebugHighlight, UIDocumentAssets};
pub use components::{
    SelectionStyle, UICanvasBindings, UICanvasCollections, UIComputedStyle, UIControlState, UIElement,
    UIGeneratedChild, UIHandleRefusal, UILayoutState, UIMarkCounts, UIPartStyles, UIText, UITextState,
    VectorImageSource, register_ui_element_components,
};
pub use dom::{
    CheckVisibilityOptions, CssStyleDeclaration, Document, DomTokenList, Element, UICollectionRow, UICollectionRows,
};
pub use ecs_dom::{UITreeView, UIWorldViews};
pub use element_image::{
    UIElementImageRefusal, UIElementImages, UIImage, UIImageParts, element_image, set_element_image,
    set_element_rgba8_image, ui_element_image_pump, ui_element_image_system, ui_image_from_parts, ui_image_parts,
};
pub use extension::{
    UIExtensionAttachments, UIExtensionElement, UIExtensionElements, UIExtensionFrame, UIExtensionRefusal,
    UIMountedExtension, UIMountedExtensions, ui_extension_system,
};
pub use media_preferences::{UIMediaPreferences, UIMediaPreferencesError, ui_media_preferences_system};
pub use mounted::compiled::UIDeclarations;
pub use mounted::{
    MountedSelection, MountedUIInstance, UICollectionChange, UICollectionRecord, UIDocumentStore, UISelectionKey,
};
pub use packages::{UIPackageDescriptor, UIPackageRefusal, UIPackageRegistry};
pub use popup::{
    OpenPopup, PlacedPopup, TooltipHover, UIPopupAnchor, UIPopupBehavior, UIPopupLayer, UIPopupTag, place_popup,
};
pub use presentation::{
    DRAW_ELEMENT, UIBindingValue, UIBindingWrite, UIDrawItem, action_id_for_node, apply_presentation_bindings,
    apply_presentation_collection_diff, clear_presentation_focus, move_presentation_focus, presentation_binding,
    presentation_checked, presentation_collection, presentation_draw_list, presentation_element_rect,
    presentation_enabled, presentation_focus_within, presentation_hidden, presentation_hit_test_window,
    presentation_number, presentation_selected_index, presentation_selected_key, presentation_selected_keys,
    presentation_state, presentation_text, presentation_text_selection, presentation_tree_expanded,
    presentation_value_as_number, replace_presentation_collection, replace_presentation_draw_list,
    set_presentation_binding, set_presentation_checked, set_presentation_class, set_presentation_enabled,
    set_presentation_hidden, set_presentation_number, set_presentation_selected_index, set_presentation_selected_key,
    set_presentation_selected_keys, set_presentation_state, set_presentation_text, set_presentation_text_ranges,
    set_presentation_text_selection, set_presentation_tree_expanded, set_presentation_value_as_number,
    try_presentation_close_popup, try_presentation_collection_focus, try_presentation_focus,
    try_presentation_open_modal, try_presentation_open_popup, try_presentation_replace_selection,
    try_presentation_scroll_into_view,
};
pub use semantics::{
    UISemanticActions, UISemanticNode, UISemanticRole, UISemanticState, UISemanticTree, UISemanticValue,
};
pub use systems::{
    UIFocusModality, UIFocusScopeFrame, UIFocusScopeKind, canvas_position_from_window, hit_test_canvas_at,
    hit_test_canvas_from_window,
};
#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;

pub mod script;
