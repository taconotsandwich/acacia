//! Main-thread replay of typed [`EditorDomOp`] writes recorded on the editor
//! session thread.

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector4};
use std::ops::Range;
use std::sync::Arc;

use crate::session_thread::{EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::World;
use acacia_editor::session::ComponentEditorSection;
use acacia_editor_rs::native::{EditorDomOp, EditorDrawItem, EditorElementImage, EditorTextUnit};
use acacia_ui_api::{UICommandError, UITextRange};
use acacia_ui_mount::dom::log_refused_write;
use acacia_ui_mount::dom::ops::{
    blur_element, class_replace, close_popup, remove_attribute, resolve_canvas, scroll_into_view, set_attribute,
    set_expanded, set_input_mode, set_read_only, set_text_content, set_value_string, show_modal, show_popover,
    to_binding_value, to_binding_write, to_collection_change, to_collection_record, to_selection_key, toggle_popover,
    with_action_sink,
};
use acacia_ui_mount::dom::style::{remove_inline_style_property, set_inline_style_property};
use acacia_ui_mount::presentation::{
    UIDrawItem, apply_presentation_bindings, apply_presentation_collection_diff, clear_presentation_focus,
    replace_presentation_collection, replace_presentation_draw_list, set_presentation_binding,
    set_presentation_checked, set_presentation_class, set_presentation_enabled, set_presentation_hidden,
    set_presentation_number, set_presentation_selected_index, set_presentation_selected_key,
    set_presentation_selected_keys, set_presentation_state, set_presentation_text_ranges,
    set_presentation_text_ranges_utf16, set_presentation_text_selection, set_presentation_text_selection_utf16,
    set_presentation_tree_expanded, set_presentation_value_as_number, try_presentation_focus,
    try_presentation_replace_selection, try_presentation_set_scroll_offset,
};
use acacia_ui_mount::{
    MountedUIInstance, UIDocumentStore, UIElementImageRefusal, UIImage, UIImageParts, set_element_image,
    set_element_rgba8_image, ui_image_from_parts,
};

pub(super) fn wire_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

pub(super) fn to_draw_item(item: &EditorDrawItem) -> UIDrawItem {
    UIDrawItem {
        kind: item.kind,
        fill_rule: item.fill_rule,
        bounds: Vector4::from_array(item.bounds),
        fill: acacia_core::engine::color(item.fill[0], item.fill[1], item.fill[2], item.fill[3]),
        stroke: acacia_core::engine::color(item.stroke[0], item.stroke[1], item.stroke[2], item.stroke[3]),
        stroke_width: item.stroke_width,
        font_size: item.font_size,
        data: item.data.clone(),
    }
}

pub(super) fn to_text_range(range: &UITextRange) -> (Range<usize>, &str) {
    (range.start as usize..range.end as usize, range.class.as_str())
}

/// Apply typed DOM writes recorded on the editor session thread to `world`
/// before its next UI layout pass. One the document refuses is logged with its
/// owning surface when known and leaves the others to land.
pub fn apply_editor_dom_ops(world: &mut World, ops: &[EditorDomOp]) {
    for op in ops {
        let canvas = wire_to_entity(op.canvas());
        let element = op.element().map(wire_to_entity);
        let target = element.unwrap_or(Entity::PLACEHOLDER);
        let resolved = resolve_canvas(world, canvas, target);
        let owner_canvas = resolved.unwrap_or(canvas);
        let applied = resolved
            .map_err(ReplayError::from)
            .and_then(|canvas| apply_one(world, canvas, target, op));
        if let Err(error) = applied {
            let owner = canvas_owner(world, owner_canvas);
            log_refused_write(
                world,
                owner.as_deref(),
                &operation_name(op),
                owner_canvas,
                element,
                error,
            );
        }
    }
}

/// The editor surface that owns `canvas` in the main thread's canvas maps.
fn canvas_owner(world: &World, canvas: Entity) -> Option<String> {
    if let Some(windows) = world.get_resource::<EditorWindowCanvases>()
        && let Some((id, _)) = windows.0.iter().find(|(_, entry)| **entry == canvas)
    {
        if ComponentEditorSection::is_section_id(id) {
            return Some(format!("inspector GUI '{id}'"));
        }
        return Some(format!("editor window '{id}'"));
    }
    if let Some(overlays) = world.get_resource::<EditorOverlayCanvases>()
        && let Some((viewport, id)) = overlays.0.iter().find_map(|(viewport, map)| {
            map.iter()
                .find(|(_, entry)| **entry == canvas)
                .map(|(id, _)| (viewport, id))
        })
    {
        return Some(format!("editor overlay '{id}' in viewport '{viewport}'"));
    }
    if let Some(settings) = world.get_resource::<EditorSettingsPageCanvas>()
        && let Some((instance, entry)) = settings.0
        && entry == canvas
    {
        return Some(format!("editor settings page {instance}"));
    }
    None
}

/// The name `op` has on the wire.
fn operation_name(op: &EditorDomOp) -> String {
    let wire = serde_json::to_value(op).unwrap_or_default();
    wire["op"].as_str().unwrap_or_default().to_owned()
}

/// The image `image` spells on the wire.
fn replayed_image(image: &EditorElementImage) -> Result<UIImage, ReplayError> {
    let texture = match *image {
        EditorElementImage::Nil => TextureRefParts::Nil,
        EditorElementImage::Asset { id } => TextureRefParts::Texture(id),
        EditorElementImage::RenderAsset { id } => TextureRefParts::RenderTexture(id),
        EditorElementImage::Runtime { handle } => TextureRefParts::RuntimeTexture(handle),
        EditorElementImage::Render { handle } => TextureRefParts::RuntimeRenderTexture(handle),
        EditorElementImage::Sprite { id } => {
            return ui_image_from_parts(UIImageParts::Sprite(id)).ok_or(ReplayError::SpriteUnavailable);
        }
        EditorElementImage::Rgba8 { .. } => unreachable!("RGBA8 element images replay through set_element_rgba8_image"),
    };
    Ok(texture_ref_from_parts(texture).into())
}

/// Why the document did not take a replayed write.
#[derive(Debug, thiserror::Error)]
enum ReplayError {
    #[error("{0}")]
    UICommand(#[from] UICommandError),
    #[error("{0}")]
    ElementImage(UIElementImageRefusal),
    #[error("a sprite needs the 2D rendering package")]
    SpriteUnavailable,
}

fn with_instance<R>(
    world: &mut World,
    canvas: Entity,
    write: impl FnOnce(&mut World, &mut MountedUIInstance) -> Result<R, UICommandError>,
) -> Result<(), ReplayError> {
    UIDocumentStore::with_instance_mut(world, canvas, write).unwrap_or(Err(UICommandError::UnknownElement))?;
    Ok(())
}

/// Run `op`, a write to `element` of the document `canvas` mounts or to the
/// document itself.
fn apply_one(world: &mut World, canvas: Entity, element: Entity, op: &EditorDomOp) -> Result<(), ReplayError> {
    match op {
        EditorDomOp::ClearFocus { .. } => with_instance(world, canvas, |w, s| {
            Ok(with_action_sink(w, |w, stream| {
                clear_presentation_focus(w, s, stream, canvas)
            }))
        }),
        EditorDomOp::SetTextContent { text, .. } => {
            with_instance(world, canvas, |w, s| set_text_content(w, s, element, text))
        }
        EditorDomOp::SetAttribute { name, value, .. } => {
            with_instance(world, canvas, |w, s| set_attribute(w, s, element, name, value))
        }
        EditorDomOp::RemoveAttribute { name, .. } => {
            with_instance(world, canvas, |w, s| remove_attribute(w, s, element, name))
        }
        EditorDomOp::SetClass { token, enabled, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_class(w, s, element, token, *enabled)
        }),
        EditorDomOp::ReplaceClass {
            old_token, new_token, ..
        } => with_instance(world, canvas, |w, s| class_replace(w, s, element, old_token, new_token)),
        EditorDomOp::SetStyleProperty { property, value, .. } => with_instance(world, canvas, |w, s| {
            set_inline_style_property(w, s, element, property, value)
        }),
        EditorDomOp::RemoveStyleProperty { property, .. } => with_instance(world, canvas, |w, s| {
            remove_inline_style_property(w, s, element, property)
        }),
        EditorDomOp::SetHidden { value, .. } => {
            with_instance(world, canvas, |w, s| set_presentation_hidden(w, s, element, *value))
        }
        EditorDomOp::SetEnabled { value, .. } => {
            with_instance(world, canvas, |w, s| set_presentation_enabled(w, s, element, *value))
        }
        EditorDomOp::SetValue { value, .. } => {
            with_instance(world, canvas, |w, s| set_value_string(w, s, element, value))
        }
        EditorDomOp::SetNumber { value, .. } => {
            with_instance(world, canvas, |w, s| set_presentation_number(w, s, element, *value))
        }
        EditorDomOp::SetValueAsNumber { value, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_value_as_number(w, s, element, *value)
        }),
        EditorDomOp::SetChecked { value, .. } => {
            with_instance(world, canvas, |w, s| set_presentation_checked(w, s, element, *value))
        }
        EditorDomOp::SetReadOnly { value, .. } => {
            with_instance(world, canvas, |w, s| set_read_only(w, s, element, *value))
        }
        EditorDomOp::SetInputMode { value, .. } => {
            with_instance(world, canvas, |w, s| set_input_mode(w, s, element, value))
        }
        EditorDomOp::SetExpanded { value, .. } => {
            with_instance(world, canvas, |w, s| set_expanded(w, s, element, *value))
        }
        EditorDomOp::SetSelectedIndex { index, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_selected_index(w, s, element, *index)
        }),
        EditorDomOp::SetSelectedKey { key, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_selected_key(w, s, element, key.as_ref().map(to_selection_key))
        }),
        EditorDomOp::SetSelectedKeys { keys, .. } => {
            let keys: Vec<_> = keys.iter().map(to_selection_key).collect();
            with_instance(world, canvas, |w, s| {
                set_presentation_selected_keys(w, s, element, &keys)
            })
        }
        EditorDomOp::SetTextSelection {
            anchor, focus, unit, ..
        } => {
            let set = match unit {
                EditorTextUnit::Utf8 => set_presentation_text_selection,
                EditorTextUnit::Utf16 => set_presentation_text_selection_utf16,
            };
            with_instance(world, canvas, |w, s| {
                set(w, s, element, *anchor as usize, *focus as usize)
            })
        }
        EditorDomOp::ReplaceSelection { text, .. } => with_instance(world, canvas, |w, s| {
            with_action_sink(w, |w, stream| {
                try_presentation_replace_selection(w, s, stream, canvas, element, text)
            })
        }),
        EditorDomOp::SetTextRanges { ranges, unit, .. } => {
            let ranges: Vec<_> = ranges.iter().map(to_text_range).collect();
            let set = match unit {
                EditorTextUnit::Utf8 => set_presentation_text_ranges,
                EditorTextUnit::Utf16 => set_presentation_text_ranges_utf16,
            };
            with_instance(world, canvas, |w, s| set(w, s, element, &ranges))
        }
        EditorDomOp::SetTreeExpanded { key, expanded, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_tree_expanded(w, s, element, &to_selection_key(key), *expanded)
        }),
        EditorDomOp::SetState { name, enabled, .. } => with_instance(world, canvas, |w, s| {
            set_presentation_state(w, s, element, name, *enabled)
        }),
        EditorDomOp::SetScrollOffset { offset, .. } => with_instance(world, canvas, |w, s| {
            with_action_sink(w, |w, stream| {
                try_presentation_set_scroll_offset(w, s, stream, canvas, element, *offset)
            })
        }),
        EditorDomOp::Focus { .. } => with_instance(world, canvas, |w, s| {
            with_action_sink(w, |w, stream| try_presentation_focus(w, s, stream, canvas, element))
        }),
        EditorDomOp::Blur { .. } => {
            blur_element(world, canvas, element)?;
            Ok(())
        }
        EditorDomOp::ShowModal { .. } => {
            show_modal(world, canvas, element, None)?;
            Ok(())
        }
        EditorDomOp::Close { .. } => {
            close_popup(world, canvas, element)?;
            Ok(())
        }
        EditorDomOp::ShowPopover { .. } => {
            show_popover(world, canvas, element, None)?;
            Ok(())
        }
        EditorDomOp::TogglePopover { force, .. } => {
            toggle_popover(world, canvas, element, *force)?;
            Ok(())
        }
        EditorDomOp::ScrollIntoView { block, inline, .. } => {
            scroll_into_view(world, canvas, element, *block, *inline)?;
            Ok(())
        }
        EditorDomOp::SetBinding { binding, value, .. } => {
            let value = to_binding_value(value)?;
            with_instance(world, canvas, |w, s| set_presentation_binding(w, s, *binding, value))
        }
        EditorDomOp::ApplyBindings { writes, .. } => {
            let writes = writes.iter().map(to_binding_write).collect::<Result<Vec<_>, _>>()?;
            with_instance(world, canvas, |w, s| apply_presentation_bindings(w, s, &writes))
        }
        EditorDomOp::ReplaceCollection {
            collection, records, ..
        } => {
            let records = records
                .iter()
                .map(to_collection_record)
                .collect::<Result<Vec<_>, _>>()?;
            with_instance(world, canvas, |w, s| {
                replace_presentation_collection(w, s, *collection, records)
            })
        }
        EditorDomOp::ApplyCollectionDiff {
            collection, changes, ..
        } => {
            let changes = changes
                .iter()
                .map(to_collection_change)
                .collect::<Result<Vec<_>, _>>()?;
            with_instance(world, canvas, |w, s| {
                apply_presentation_collection_diff(w, s, *collection, &changes)
            })
        }
        EditorDomOp::ReplaceDrawList { items, .. } => {
            let items = items.iter().map(to_draw_item).collect();
            with_instance(world, canvas, |w, s| {
                replace_presentation_draw_list(w, s, element, items)
            })
        }
        EditorDomOp::SetImage { image, .. } => match image {
            EditorElementImage::Rgba8 { width, height, pixels } => {
                set_element_rgba8_image(world, canvas, element, *width, *height, Arc::from(pixels.as_slice()))
                    .map_err(ReplayError::ElementImage)
            }
            other => {
                set_element_image(world, canvas, element, replayed_image(other)?).map_err(ReplayError::ElementImage)
            }
        },
    }
}
