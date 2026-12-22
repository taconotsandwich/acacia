//! Thin DOM [`Element`] handle scoped to a [`Document`].

use acacia_core::Entity;
use acacia_ui_api::{
    DomRect, UICollectionKey, UICommandError, UIEvent, UIListener, UIListenerId, UIListenerOptions, UIScrollAlignment,
    UITextRange,
};
use glam::Vec2;

use super::api::{CssStyleDeclaration, Document, DomBackend, DomTokenList};
use super::ops::{
    add_canvas_event_listener, blur_element, check_visibility, close_popup, dispatch_event, expanded,
    from_selection_key, get_attribute, get_bounding_client_rect, get_value_string, has_attribute, input_mode,
    read_only, remove_attribute, remove_canvas_event_listener, scroll_extent, scroll_into_view, scroll_offset,
    set_attribute, set_expanded, set_input_mode, set_read_only, set_text_content, set_value_string, show_modal,
    show_popover, text_content, to_selection_key, toggle_popover, with_action_sink,
};
use super::topology::{append_element, clone_node, clone_node_into, remove_element};
use crate::UIDocumentStore;
use crate::action_events::dispatch::{add_reserved_event_listener_in_world, remove_reserved_event_listener_in_world};
use crate::components::UIElement;
use crate::ecs_dom::ui_parent;
use crate::element_image::{UIElementImage, set_element_image};
use crate::presentation::{
    UIDrawItem, presentation_checked, presentation_enabled, presentation_focus_within, presentation_hidden,
    presentation_selected_index, presentation_selected_key, presentation_selected_keys, presentation_state,
    presentation_text_selection, presentation_tree_expanded, presentation_value_as_number,
    replace_presentation_draw_list, set_presentation_checked, set_presentation_enabled, set_presentation_hidden,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
    set_presentation_state, set_presentation_text_ranges, set_presentation_text_selection,
    set_presentation_tree_expanded, set_presentation_value_as_number, try_presentation_focus,
    try_presentation_replace_selection, try_presentation_set_scroll_offset,
};

/// What [`Element::check_visibility`] looks at besides `display`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CheckVisibilityOptions {
    /// Also answer `false` for an element whose `visibility` is not `visible`.
    pub visibility_property: bool,
}

/// Thin DOM element handle scoped to a [`Document`].
#[derive(Clone, Copy)]
pub struct Element<'a, 'w> {
    pub(crate) doc: &'a Document<'w>,
    pub(crate) entity: Entity,
}

impl<'a, 'w> Element<'a, 'w> {
    /// Underlying ECS entity representing this DOM element.
    pub const fn entity(&self) -> Entity {
        self.entity
    }

    /// First descendant element matching CSS selector `selector`.
    pub fn query_selector(&self, selector: &str) -> Option<Element<'a, 'w>> {
        let entity = self
            .doc
            .with_instance(|world, state| state.query_selector_in(world, self.entity, selector))
            .flatten()?;
        Some(Element { doc: self.doc, entity })
    }

    /// All descendant elements matching CSS selector `selector` in document order.
    pub fn query_selector_all(&self, selector: &str) -> Vec<Element<'a, 'w>> {
        let entities = self
            .doc
            .with_instance(|world, state| state.query_selector_all_in(world, self.entity, selector))
            .flatten()
            .unwrap_or_default();
        entities
            .into_iter()
            .map(|entity| Element { doc: self.doc, entity })
            .collect()
    }

    /// Lowercase element tag name (or empty string if stale).
    pub fn tag_name(&self) -> String {
        self.doc
            .with_world(|world| world.get::<UIElement>(self.entity).map(|el| el.tag.clone()))
            .unwrap_or_default()
    }

    /// Element's `id` (or `acacia-id`) attribute, or empty string if absent.
    pub fn id(&self) -> String {
        self.doc
            .with_world(|world| {
                world
                    .get::<UIElement>(self.entity)
                    .and_then(|el| el.id.clone().or_else(|| el.local_id.clone()))
            })
            .unwrap_or_default()
    }

    /// Parent element inside this document, or `None` for the root or detached nodes.
    pub fn parent_element(&self) -> Option<Element<'a, 'w>> {
        let parent = self
            .doc
            .with_instance(|world, state| ui_parent(world, state.root(), self.entity))
            .flatten()?;
        Some(Element {
            doc: self.doc,
            entity: parent,
        })
    }

    /// Read text content of this element.
    pub fn text_content(&self) -> String {
        self.doc
            .with_instance(|world, state| text_content(world, state, self.entity).ok())
            .flatten()
            .unwrap_or_default()
    }

    /// Replace text content of this element.
    pub fn set_text_content(&self, text: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let value = text.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_text_content(world, state, entity, &value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read attribute `name`.
    pub fn get_attribute(&self, name: &str) -> Option<String> {
        self.doc
            .with_instance(|world, state| get_attribute(world, state, self.entity, name).ok())
            .flatten()
            .flatten()
    }

    /// Write attribute `name` to `value`.
    pub fn set_attribute(&self, name: &str, value: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let name = name.to_owned();
        let value = value.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_attribute(world, state, entity, &name, &value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Remove attribute `name`.
    pub fn remove_attribute(&self, name: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let name = name.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                remove_attribute(world, state, entity, &name)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether attribute `name` is present on this element.
    pub fn has_attribute(&self, name: &str) -> bool {
        self.doc
            .with_instance(|world, state| has_attribute(world, state, self.entity, name).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Whether this element carries the HTML `hidden` attribute.
    pub fn hidden(&self) -> bool {
        self.doc
            .with_instance(|world, state| presentation_hidden(world, state, self.entity).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set or clear the HTML `hidden` attribute.
    pub fn set_hidden(&self, value: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_hidden(world, state, entity, value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether this control is disabled.
    pub fn disabled(&self) -> bool {
        !self.enabled()
    }

    /// Set whether this control is disabled.
    pub fn set_disabled(&self, value: bool) -> Result<bool, UICommandError> {
        self.set_enabled(!value)
    }

    /// Whether this control is enabled.
    pub fn enabled(&self) -> bool {
        self.doc
            .with_instance(|world, state| presentation_enabled(world, state, self.entity).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set whether this control is enabled.
    pub fn set_enabled(&self, value: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_enabled(world, state, entity, value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read control value as string.
    pub fn value(&self) -> String {
        self.doc
            .with_instance(|world, state| get_value_string(world, state, self.entity).ok())
            .flatten()
            .unwrap_or_default()
    }

    /// Write control value as string.
    pub fn set_value(&self, value: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let value = value.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_value_string(world, state, entity, &value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read HTML `valueAsNumber` for numeric, range, or date/time inputs.
    pub fn value_as_number(&self) -> Option<f64> {
        self.doc
            .with_instance(|world, state| presentation_value_as_number(world, state, self.entity).ok())
            .flatten()
            .flatten()
    }

    /// Write HTML `valueAsNumber` (or clear with `None`).
    pub fn set_value_as_number(&self, value: Option<f64>) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_value_as_number(world, state, entity, value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether a two-state control (checkbox/radio) is checked.
    pub fn checked(&self) -> bool {
        self.doc
            .with_instance(|world, state| presentation_checked(world, state, self.entity).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set checked state on a two-state control.
    pub fn set_checked(&self, value: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_checked(world, state, entity, value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether `readonly` is set on this control.
    pub fn read_only(&self) -> bool {
        self.doc
            .with_instance(|world, state| read_only(world, state, self.entity).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set or clear `readonly` on this control.
    pub fn set_read_only(&self, value: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| set_read_only(world, state, entity, value))
                .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read `inputmode` attribute value.
    pub fn input_mode(&self) -> String {
        self.doc
            .with_instance(|world, state| input_mode(world, state, self.entity).ok())
            .flatten()
            .unwrap_or_default()
    }

    /// Write `inputmode` attribute value.
    pub fn set_input_mode(&self, value: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let value = value.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_input_mode(world, state, entity, &value)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read expanded state (`<details>` or `aria-expanded`).
    pub fn expanded(&self) -> bool {
        self.doc
            .with_instance(|world, state| expanded(world, state, self.entity).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set expanded state (`<details>` or `aria-expanded`).
    pub fn set_expanded(&self, value: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| set_expanded(world, state, entity, value))
                .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Selected option/item index, if any.
    pub fn selected_index(&self) -> Option<i64> {
        self.doc
            .with_instance(|world, state| presentation_selected_index(world, state, self.entity).ok())
            .flatten()
            .flatten()
    }

    /// Set or clear selected index.
    pub fn set_selected_index(&self, index: Option<i64>) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_selected_index(world, state, entity, index)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Selected collection/option key, if any.
    pub fn selected_key(&self) -> Option<UICollectionKey> {
        self.doc
            .with_instance(|world, state| {
                presentation_selected_key(world, state, self.entity)
                    .ok()
                    .flatten()
                    .map(|key| from_selection_key(&key))
            })
            .flatten()
    }

    /// Set or clear single selected key.
    pub fn set_selected_key(&self, key: Option<&UICollectionKey>) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let key = key.map(to_selection_key);
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_selected_key(world, state, entity, key)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// All selected keys on a selectable view or multi-select.
    pub fn selected_keys(&self) -> Vec<UICollectionKey> {
        self.doc
            .with_instance(|world, state| {
                presentation_selected_keys(world, state, self.entity)
                    .map(|keys| keys.iter().map(from_selection_key).collect())
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Replace selected keys on a selectable view or multi-select.
    pub fn set_selected_keys(&self, keys: &[UICollectionKey]) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let converted: Vec<_> = keys.iter().map(to_selection_key).collect();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_selected_keys(world, state, entity, &converted)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Read text field selection `(anchor, focus)` UTF-8 byte offsets.
    pub fn text_selection(&self) -> Option<(u32, u32)> {
        self.doc
            .with_instance(|world, state| {
                presentation_text_selection(world, state, self.entity)
                    .ok()
                    .map(|(a, f)| (a as u32, f as u32))
            })
            .flatten()
    }

    /// Set text field selection `(anchor, focus)` UTF-8 byte offsets.
    pub fn set_text_selection(&self, anchor: u32, focus: u32) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_text_selection(world, state, entity, anchor as usize, focus as usize)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Replace the current text selection in a text control with `text`.
    pub fn replace_selection(&self, text: &str) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let text = text.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                with_action_sink(world, |world, stream| {
                    try_presentation_replace_selection(world, state, stream, canvas, entity, &text)
                })
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Replace styled text ranges on this element.
    pub fn set_text_ranges(&self, ranges: &[UITextRange]) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let owned: Vec<(std::ops::Range<usize>, String)> = ranges
            .iter()
            .map(|r| (r.start as usize..r.end as usize, r.class.clone()))
            .collect();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                let borrowed: Vec<_> = owned
                    .iter()
                    .map(|(range, class)| (range.clone(), class.as_str()))
                    .collect();
                set_presentation_text_ranges(world, state, entity, &borrowed)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether tree branch `key` is expanded on a tree view.
    pub fn get_tree_expanded(&self, key: &UICollectionKey) -> Result<bool, UICommandError> {
        let sel_key = to_selection_key(key);
        self.doc
            .with_instance(|world, state| presentation_tree_expanded(world, state, self.entity, &sel_key))
            .unwrap_or(Err(UICommandError::UnknownElement))
    }

    /// Expand or collapse tree branch `key` on a tree view.
    pub fn set_tree_expanded(&self, key: &UICollectionKey, expanded: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let sel_key = to_selection_key(key);
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_tree_expanded(world, state, entity, &sel_key, expanded)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Whether custom CSS state `:state(name)` is active on this element.
    pub fn get_state(&self, name: &str) -> bool {
        self.doc
            .with_instance(|world, state| presentation_state(world, state, self.entity, name).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Set or clear custom CSS state `:state(name)` on this element.
    pub fn set_state(&self, name: &str, enabled: bool) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let name = name.to_owned();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                set_presentation_state(world, state, entity, &name, enabled)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Replace the draw list of a `<canvas>` element.
    pub fn replace_draw_list(&self, items: &[UIDrawItem]) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        let owned = items.to_vec();
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                replace_presentation_draw_list(world, state, entity, owned)
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Bind or clear a render texture handle displayed by this element.
    pub fn set_render_texture(&self, texture: Option<u64>) -> Result<(), UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(()), move |world| {
            set_element_image(world, canvas, entity, texture.map(UIElementImage::RenderTexture))
                .map_err(|_| UICommandError::UnknownElement)
        })
    }

    /// Bind or clear a runtime texture handle displayed by this element.
    pub fn set_texture(&self, texture: Option<u64>) -> Result<(), UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(()), move |world| {
            set_element_image(world, canvas, entity, texture.map(UIElementImage::Texture))
                .map_err(|_| UICommandError::UnknownElement)
        })
    }

    /// Live token list of this element's CSS classes.
    pub const fn class_list(&self) -> DomTokenList<'a, 'w> {
        DomTokenList::new(*self)
    }

    /// Live inline CSS declaration block of this element.
    pub const fn style(&self) -> CssStyleDeclaration<'a, 'w> {
        CssStyleDeclaration::new(*self)
    }

    /// Whether this element is visible, by the styles of the last UI update.
    ///
    /// It is not when it or an ancestor has `display: none`, when a collapsed
    /// split pane holds it, or when it is no longer in the document.
    /// `visibility` counts only through `options`; opacity, scrolling and
    /// what covers the element never do.
    pub fn check_visibility(&self, options: CheckVisibilityOptions) -> bool {
        self.doc
            .with_instance(|world, state| check_visibility(world, state, self.entity, options))
            .unwrap_or(false)
    }

    /// Bounding rectangle in logical window coordinates.
    pub fn get_bounding_client_rect(&self) -> DomRect {
        self.doc
            .with_instance(|world, state| get_bounding_client_rect(world, state, self.entity).ok())
            .flatten()
            .unwrap_or_default()
    }

    /// Scroll offset `(x, y)` in logical pixels.
    pub fn scroll_offset(&self) -> Vec2 {
        let [x, y] = self
            .doc
            .with_instance(|world, state| scroll_offset(world, state, self.entity).unwrap_or([0.0, 0.0]))
            .unwrap_or([0.0, 0.0]);
        Vec2::new(x, y)
    }

    /// Set scroll offset `(x, y)` in logical pixels.
    pub fn set_scroll_offset(&self, offset: Vec2) -> Result<bool, UICommandError> {
        if !offset.x.is_finite() || !offset.y.is_finite() {
            return Err(UICommandError::WrongValueKind);
        }
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                with_action_sink(world, |world, stream| {
                    try_presentation_set_scroll_offset(world, state, stream, canvas, entity, [offset.x, offset.y])
                })
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Register a DOM event listener on this element.
    pub fn add_event_listener(
        &self,
        event_type: &str,
        options: UIListenerOptions,
        listener: UIListener,
    ) -> Result<UIListenerId, UICommandError> {
        let callback = acacia_ui_api::engine::ui_listener_callback(listener);
        let canvas = self.doc.canvas();
        let entity = self.entity;
        match self.doc.backend() {
            DomBackend::Direct(world) => {
                UIDocumentStore::with_instance_mut(&mut world.borrow_mut(), canvas, |world, state| {
                    state.add_event_listener(world, entity, event_type, options, callback)
                })
                .unwrap_or(Err(UICommandError::UnknownElement))
            }
            DomBackend::Deferred { world, reserved, .. } => {
                if let Some(id) = add_canvas_event_listener(
                    world.world(),
                    canvas,
                    entity,
                    event_type,
                    options,
                    std::sync::Arc::clone(&callback),
                ) {
                    return Ok(id);
                }
                if reserved.borrow().contains(&entity) {
                    return add_reserved_event_listener_in_world(
                        world.world(),
                        canvas,
                        entity,
                        event_type,
                        options,
                        callback,
                    );
                }
                Err(UICommandError::TransactionRejected)
            }
        }
    }

    /// Remove a previously registered DOM event listener from this element.
    pub fn remove_event_listener(&self, listener: UIListenerId) -> bool {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        match self.doc.backend() {
            DomBackend::Direct(world) => {
                UIDocumentStore::with_instance_mut(&mut world.borrow_mut(), canvas, |world, state| {
                    state.remove_event_listener(world, entity, listener)
                })
                .unwrap_or(false)
            }
            DomBackend::Deferred { world, reserved, .. } => {
                if remove_canvas_event_listener(world.world(), canvas, entity, listener) {
                    return true;
                }
                reserved.borrow().contains(&entity)
                    && remove_reserved_event_listener_in_world(world.world(), entity, listener)
            }
        }
    }

    /// Dispatch a synthetic DOM event on this element, returning `true` if
    /// default action was not canceled (`!event.default_prevented()`).
    pub fn dispatch_event(&self, event: &mut UIEvent) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        match self.doc.backend() {
            DomBackend::Direct(world) => dispatch_event(&mut world.borrow_mut(), canvas, entity, event),
            DomBackend::Deferred { push, .. } => {
                let mut cloned = event.clone();
                push(
                    Vec::new(),
                    Box::new(move |world| {
                        let _ = dispatch_event(world, canvas, entity, &mut cloned);
                    }),
                );
                Ok(true)
            }
        }
    }

    /// Move keyboard focus to this element.
    pub fn focus(&self) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                with_action_sink(world, |world, stream| {
                    try_presentation_focus(world, state, stream, canvas, entity)
                })
            })
            .unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Remove keyboard focus if this element currently holds it.
    pub fn blur(&self) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc
            .mutate_or_defer(Ok(true), move |world| blur_element(world, canvas, entity))
    }

    /// Open this `<dialog>` element modally.
    pub fn show_modal(&self) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc
            .mutate_or_defer(Ok(true), move |world| show_modal(world, canvas, entity, None))
    }

    /// Close this `<dialog>` or popup element.
    pub fn close(&self) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc
            .mutate_or_defer(Ok(true), move |world| close_popup(world, canvas, entity))
    }

    /// Show this popover element.
    pub fn show_popover(&self) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc
            .mutate_or_defer(Ok(true), move |world| show_popover(world, canvas, entity, None))
    }

    /// Hide this popover element.
    pub fn hide_popover(&self) -> Result<bool, UICommandError> {
        self.close()
    }

    /// Toggle this popover element open or closed, returning whether it is open.
    pub fn toggle_popover(&self, force: Option<bool>) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(force.unwrap_or(true)), move |world| {
            toggle_popover(world, canvas, entity, force)
        })
    }

    /// Scroll this element into view inside its scroll ancestors.
    pub fn scroll_into_view(
        &self,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    ) -> Result<bool, UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc.mutate_or_defer(Ok(true), move |world| {
            scroll_into_view(world, canvas, entity, block, inline)
        })
    }

    /// Append `child` as the last child of this element.
    pub fn append(&self, child: &Element<'_, 'w>) -> Result<(), UICommandError> {
        let canvas = self.doc.canvas();
        let parent = self.entity;
        let child_entity = child.entity;
        self.doc
            .mutate_or_defer(Ok(()), move |world| append_element(world, canvas, parent, child_entity))
    }

    /// Remove this element (and its descendants) from the document and despawn it.
    pub fn remove(&self) -> Result<(), UICommandError> {
        let canvas = self.doc.canvas();
        let entity = self.entity;
        self.doc
            .mutate_or_defer(Ok(()), move |world| remove_element(world, canvas, entity))
    }

    /// Clone this element (shallow when `deep == false`, whole subtree when
    /// `deep == true`) into a detached element owned by the same document.
    pub fn clone_node(&self, deep: bool) -> Result<Element<'a, 'w>, UICommandError> {
        let canvas = self.doc.canvas();
        let source = self.entity;
        match self.doc.backend() {
            DomBackend::Direct(world) => {
                let entity = clone_node(&mut world.borrow_mut(), canvas, source, deep)?;
                Ok(Element { doc: self.doc, entity })
            }
            DomBackend::Deferred { world, push, reserved } => {
                let valid = reserved.borrow().contains(&source)
                    || self
                        .doc
                        .with_instance(|w, state| state.resolve(w, source).ok())
                        .flatten()
                        .is_some();
                if !valid {
                    return Err(UICommandError::UnknownElement);
                }
                let entity = world.reserve_entity();
                reserved.borrow_mut().push(entity);
                push(
                    vec![entity],
                    Box::new(move |world| {
                        let _ = clone_node_into(world, canvas, source, entity, deep);
                    }),
                );
                Ok(Element { doc: self.doc, entity })
            }
        }
    }

    /// Engine helper: scroll extent `[width, height]` in logical pixels.
    pub(crate) fn scroll_extent_internal(&self) -> Vec2 {
        let [w, h] = self
            .doc
            .with_instance(|world, state| scroll_extent(world, state, self.entity).unwrap_or([0.0, 0.0]))
            .unwrap_or([0.0, 0.0]);
        Vec2::new(w, h)
    }

    /// Engine helper: whether keyboard focus lies within this element or a
    /// canvas mounted inside it.
    pub(crate) fn focus_within_internal(&self) -> bool {
        self.doc
            .with_world(|world| {
                let store = world.get_resource::<UIDocumentStore>()?;
                presentation_focus_within(world, &store, self.entity).ok()
            })
            .unwrap_or(false)
    }
}
