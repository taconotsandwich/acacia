//! Main-thread replay of typed [`EditorDomOp`] writes recorded on the editor
//! session thread.

use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_editor_rs::native::{EditorDomOp, EditorDrawItem};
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
    set_presentation_text_selection, set_presentation_tree_expanded, set_presentation_value_as_number,
    try_presentation_focus, try_presentation_replace_selection, try_presentation_set_scroll_offset,
};
use acacia_ui_mount::{MountedUIInstance, UIDocumentStore, UIElementImage, set_element_image};

fn wire_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

fn with_element_instance<R>(
    world: &mut World,
    canvas_bits: u64,
    element_bits: u64,
    f: impl FnOnce(&mut World, &mut MountedUIInstance, Entity, Entity) -> R,
) {
    let element = wire_to_entity(element_bits);
    let Ok(canvas) = resolve_canvas(world, wire_to_entity(canvas_bits), element) else {
        return;
    };
    let _ = UIDocumentStore::with_instance_mut(world, canvas, |world, state| f(world, state, canvas, element));
}

fn with_canvas_instance<R>(
    world: &mut World,
    canvas_bits: u64,
    f: impl FnOnce(&mut World, &mut MountedUIInstance, Entity) -> R,
) {
    let canvas = wire_to_entity(canvas_bits);
    if canvas == Entity::PLACEHOLDER {
        return;
    }
    let _ = UIDocumentStore::with_instance_mut(world, canvas, |world, state| f(world, state, canvas));
}

fn to_draw_item(item: &EditorDrawItem) -> UIDrawItem {
    UIDrawItem {
        kind: item.kind,
        fill_rule: item.fill_rule,
        bounds: item.bounds,
        fill: Color::new(item.fill[0], item.fill[1], item.fill[2], item.fill[3]),
        stroke: Color::new(item.stroke[0], item.stroke[1], item.stroke[2], item.stroke[3]),
        stroke_width: item.stroke_width,
        font_size: item.font_size,
        data: item.data.clone(),
    }
}

/// Apply typed DOM writes recorded on the editor session thread to `world`
/// before its next UI layout pass.
pub fn apply_editor_dom_ops(world: &mut World, ops: &[EditorDomOp]) {
    for op in ops {
        apply_one(world, op);
    }
}

fn apply_one(world: &mut World, op: &EditorDomOp) {
    match op {
        EditorDomOp::ClearFocus { canvas } => {
            with_canvas_instance(world, *canvas, |w, s, c| {
                with_action_sink(w, |w, stream| clear_presentation_focus(w, s, stream, c))
            });
        }
        EditorDomOp::SetTextContent { canvas, element, text } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| set_text_content(w, s, el, text));
        }
        EditorDomOp::SetAttribute {
            canvas,
            element,
            name,
            value,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_attribute(w, s, el, name, value)
            });
        }
        EditorDomOp::RemoveAttribute { canvas, element, name } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| remove_attribute(w, s, el, name));
        }
        EditorDomOp::SetClass {
            canvas,
            element,
            token,
            enabled,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_class(w, s, el, token, *enabled)
            });
        }
        EditorDomOp::ReplaceClass {
            canvas,
            element,
            old_token,
            new_token,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                class_replace(w, s, el, old_token, new_token)
            });
        }
        EditorDomOp::SetStyleProperty {
            canvas,
            element,
            property,
            value,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_inline_style_property(w, s, el, property, value)
            });
        }
        EditorDomOp::RemoveStyleProperty {
            canvas,
            element,
            property,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                remove_inline_style_property(w, s, el, property)
            });
        }
        EditorDomOp::SetHidden { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_hidden(w, s, el, *value)
            });
        }
        EditorDomOp::SetEnabled { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_enabled(w, s, el, *value)
            });
        }
        EditorDomOp::SetValue { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_value_string(w, s, el, value)
            });
        }
        EditorDomOp::SetNumber { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_number(w, s, el, *value)
            });
        }
        EditorDomOp::SetValueAsNumber { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_value_as_number(w, s, el, *value)
            });
        }
        EditorDomOp::SetChecked { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_checked(w, s, el, *value)
            });
        }
        EditorDomOp::SetReadOnly { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| set_read_only(w, s, el, *value));
        }
        EditorDomOp::SetInputMode { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| set_input_mode(w, s, el, value));
        }
        EditorDomOp::SetExpanded { canvas, element, value } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| set_expanded(w, s, el, *value));
        }
        EditorDomOp::SetSelectedIndex { canvas, element, index } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_selected_index(w, s, el, *index)
            });
        }
        EditorDomOp::SetSelectedKey { canvas, element, key } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_selected_key(w, s, el, key.as_ref().map(to_selection_key))
            });
        }
        EditorDomOp::SetSelectedKeys { canvas, element, keys } => {
            let converted: Vec<_> = keys.iter().map(to_selection_key).collect();
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_selected_keys(w, s, el, &converted)
            });
        }
        EditorDomOp::SetTextSelection {
            canvas,
            element,
            anchor,
            focus,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_text_selection(w, s, el, *anchor as usize, *focus as usize)
            });
        }
        EditorDomOp::ReplaceSelection { canvas, element, text } => {
            with_element_instance(world, *canvas, *element, |w, s, c, el| {
                with_action_sink(w, |w, stream| {
                    try_presentation_replace_selection(w, s, stream, c, el, text)
                })
            });
        }
        EditorDomOp::SetTextRanges {
            canvas,
            element,
            ranges,
        } => {
            let converted: Vec<_> = ranges
                .iter()
                .map(|r| (r.start as usize..r.end as usize, r.class.as_str()))
                .collect();
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_text_ranges(w, s, el, &converted)
            });
        }
        EditorDomOp::SetTreeExpanded {
            canvas,
            element,
            key,
            expanded,
        } => {
            let converted = to_selection_key(key);
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_tree_expanded(w, s, el, &converted, *expanded)
            });
        }
        EditorDomOp::SetState {
            canvas,
            element,
            name,
            enabled,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                set_presentation_state(w, s, el, name, *enabled)
            });
        }
        EditorDomOp::SetScrollOffset {
            canvas,
            element,
            offset,
        } => {
            with_element_instance(world, *canvas, *element, |w, s, c, el| {
                with_action_sink(w, |w, stream| {
                    try_presentation_set_scroll_offset(w, s, stream, c, el, *offset)
                })
            });
        }
        EditorDomOp::Focus { canvas, element } => {
            with_element_instance(world, *canvas, *element, |w, s, c, el| {
                with_action_sink(w, |w, stream| try_presentation_focus(w, s, stream, c, el))
            });
        }
        EditorDomOp::Blur { canvas, element } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = blur_element(world, resolved, el);
            }
        }
        EditorDomOp::ShowModal { canvas, element } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = show_modal(world, resolved, el, None);
            }
        }
        EditorDomOp::Close { canvas, element } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = close_popup(world, resolved, el);
            }
        }
        EditorDomOp::ShowPopover { canvas, element } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = show_popover(world, resolved, el, None);
            }
        }
        EditorDomOp::TogglePopover { canvas, element, force } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = toggle_popover(world, resolved, el, *force);
            }
        }
        EditorDomOp::ScrollIntoView {
            canvas,
            element,
            block,
            inline,
        } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = scroll_into_view(world, resolved, el, *block, *inline);
            }
        }
        EditorDomOp::SetBinding { canvas, binding, value } => {
            let Ok(converted) = to_binding_value(value) else {
                return;
            };
            with_canvas_instance(world, *canvas, |w, s, _| {
                set_presentation_binding(w, s, *binding, converted)
            });
        }
        EditorDomOp::ApplyBindings { canvas, writes } => {
            let Ok(converted) = writes.iter().map(to_binding_write).collect::<Result<Vec<_>, _>>() else {
                return;
            };
            with_canvas_instance(world, *canvas, |w, s, _| apply_presentation_bindings(w, s, &converted));
        }
        EditorDomOp::ReplaceCollection {
            canvas,
            collection,
            records,
        } => {
            let Ok(converted) = records.iter().map(to_collection_record).collect::<Result<Vec<_>, _>>() else {
                return;
            };
            with_canvas_instance(world, *canvas, |w, s, _| {
                replace_presentation_collection(w, s, *collection, converted)
            });
        }
        EditorDomOp::ApplyCollectionDiff {
            canvas,
            collection,
            changes,
        } => {
            let Ok(converted) = changes.iter().map(to_collection_change).collect::<Result<Vec<_>, _>>() else {
                return;
            };
            with_canvas_instance(world, *canvas, |w, s, _| {
                apply_presentation_collection_diff(w, s, *collection, &converted)
            });
        }
        EditorDomOp::ReplaceDrawList { canvas, element, items } => {
            let converted: Vec<_> = items.iter().map(to_draw_item).collect();
            with_element_instance(world, *canvas, *element, |w, s, _, el| {
                replace_presentation_draw_list(w, s, el, converted)
            });
        }
        EditorDomOp::SetRenderTexture {
            canvas,
            element,
            texture,
        } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = set_element_image(world, resolved, el, texture.map(UIElementImage::RenderTexture));
            }
        }
        EditorDomOp::SetTexture {
            canvas,
            element,
            texture,
        } => {
            let el = wire_to_entity(*element);
            if let Ok(resolved) = resolve_canvas(world, wire_to_entity(*canvas), el) {
                let _ = set_element_image(world, resolved, el, texture.map(UIElementImage::Texture));
            }
        }
    }
}
