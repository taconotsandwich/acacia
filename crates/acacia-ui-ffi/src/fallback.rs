//! Optional thread-local fallback hook for threads that hold no ECS UI world
//! (such as the editor session thread forwarding DOM operations to the host
//! main thread).
//!
//! Runtime gameplay threads enter a `World` directly and never install a
//! fallback; this module contains no cross-thread channel, snapshot, or proxy
//! machinery of its own.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_scripting_core::StatusCode;
use acacia_ui_api::{
    DomRect, UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord,
    UIDocumentInstanceId, UIScrollAlignment, UITextRange, UIValue,
};
use acacia_ui_mount::UIDrawItem;

use crate::helpers::no_world_status;

/// Fallback handler consulted by `acacia-ui-ffi` DOM exports only when no ECS
/// `World` is entered on the calling thread.
///
/// Every live-world-only method defaults to [`StatusCode::Unsupported`].
pub trait UIDomFallback {
    fn is_mounted(&self, _canvas: Entity) -> bool {
        false
    }

    fn document_instance(&self, _canvas: Entity) -> Option<UIDocumentInstanceId> {
        None
    }

    fn root(&self, _canvas: Entity) -> Option<Entity> {
        None
    }

    fn get_element(&self, _canvas: Entity, _element: Entity) -> bool {
        false
    }

    fn get_element_by_id(&self, _canvas: Entity, _id: &str) -> Option<Entity> {
        None
    }

    fn get_bounding_client_rect(&self, _canvas: Entity, _element: Entity) -> Result<DomRect, StatusCode> {
        Err(no_world_status())
    }

    fn scroll_offset(&self, _canvas: Entity, _element: Entity) -> Result<[f32; 2], StatusCode> {
        Err(no_world_status())
    }

    fn clear_focus(&self, _canvas: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_content(&self, _canvas: Entity, _element: Entity, _text: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_attribute(&self, _canvas: Entity, _element: Entity, _name: &str, _value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn remove_attribute(&self, _canvas: Entity, _element: Entity, _name: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn class_set(&self, _canvas: Entity, _element: Entity, _token: &str, _enabled: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn class_replace(
        &self,
        _canvas: Entity,
        _element: Entity,
        _old_token: &str,
        _new_token: &str,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn style_set_property(
        &self,
        _canvas: Entity,
        _element: Entity,
        _property: &str,
        _value: &str,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn style_remove_property(&self, _canvas: Entity, _element: Entity, _property: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_hidden(&self, _canvas: Entity, _element: Entity, _value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_enabled(&self, _canvas: Entity, _element: Entity, _value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_value(&self, _canvas: Entity, _element: Entity, _value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_value_as_number(&self, _canvas: Entity, _element: Entity, _value: Option<f64>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_checked(&self, _canvas: Entity, _element: Entity, _value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_read_only(&self, _canvas: Entity, _element: Entity, _value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_input_mode(&self, _canvas: Entity, _element: Entity, _value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_expanded(&self, _canvas: Entity, _element: Entity, _value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_index(&self, _canvas: Entity, _element: Entity, _index: Option<i64>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_key(
        &self,
        _canvas: Entity,
        _element: Entity,
        _key: Option<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_keys(
        &self,
        _canvas: Entity,
        _element: Entity,
        _keys: Vec<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_selection(
        &self,
        _canvas: Entity,
        _element: Entity,
        _anchor: u32,
        _focus: u32,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_selection(&self, _canvas: Entity, _element: Entity, _text: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_ranges(
        &self,
        _canvas: Entity,
        _element: Entity,
        _ranges: Vec<UITextRange>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_tree_expanded(
        &self,
        _canvas: Entity,
        _element: Entity,
        _key: UICollectionKey,
        _expanded: bool,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_state(&self, _canvas: Entity, _element: Entity, _name: &str, _enabled: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_scroll_offset(&self, _canvas: Entity, _element: Entity, _offset: [f32; 2]) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn focus(&self, _canvas: Entity, _element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn blur(&self, _canvas: Entity, _element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn show_modal(&self, _canvas: Entity, _element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn close(&self, _canvas: Entity, _element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn show_popover(&self, _canvas: Entity, _element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn toggle_popover(&self, _canvas: Entity, _element: Entity, _force: Option<bool>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn scroll_into_view(
        &self,
        _canvas: Entity,
        _element: Entity,
        _block: UIScrollAlignment,
        _inline: UIScrollAlignment,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_binding(&self, _canvas: Entity, _binding: UIBindingId, _value: UIValue) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn apply_bindings(&self, _canvas: Entity, _writes: Vec<UIBindingWrite>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_collection(
        &self,
        _canvas: Entity,
        _collection: UICollectionId,
        _records: Vec<UICollectionRecord>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn apply_collection_diff(
        &self,
        _canvas: Entity,
        _collection: UICollectionId,
        _changes: Vec<UICollectionChange>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_draw_list(
        &self,
        _canvas: Entity,
        _element: Entity,
        _items: Vec<UIDrawItem>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_render_texture(&self, _canvas: Entity, _element: Entity, _texture: Option<u64>) -> Result<(), StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_texture(&self, _canvas: Entity, _element: Entity, _texture: Option<u64>) -> Result<(), StatusCode> {
        Err(StatusCode::Unsupported)
    }
}

thread_local! {
    static FALLBACK: RefCell<Option<Rc<dyn UIDomFallback>>> = const { RefCell::new(None) };
}

/// Keeps a [`UIDomFallback`] installed on the current thread until dropped,
/// restoring whatever fallback was previously bound.
pub struct UIDomFallbackGuard {
    previous: Option<Rc<dyn UIDomFallback>>,
}

impl Drop for UIDomFallbackGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FALLBACK.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// Bind `fallback` on the current thread for the lifetime of the returned guard.
pub fn bind_dom_fallback(fallback: Rc<dyn UIDomFallback>) -> UIDomFallbackGuard {
    let previous = FALLBACK.with(|slot| slot.replace(Some(fallback)));
    UIDomFallbackGuard { previous }
}

/// Invoke `f` with the fallback currently bound to this thread, if any.
pub(crate) fn with_dom_fallback<R>(f: impl FnOnce(&dyn UIDomFallback) -> R) -> Option<R> {
    let fallback = FALLBACK.with(|slot| slot.borrow().clone())?;
    Some(f(fallback.as_ref()))
}
