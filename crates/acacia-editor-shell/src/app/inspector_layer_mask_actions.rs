use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::command_helpers::{note_settings_apply_on_next_play, run_command};
use super::inspector_helpers::layer_mask_bit_set;

pub(super) fn wire_layer_mask_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    playing: &Rc<RefCell<bool>>,
) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_layer_mask_bit_set(|raw_mask, bit| layer_mask_bit_set(raw_mask.as_str(), bit));

    bridge.on_edit_layer_mask_bit({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |route, component, field_key, raw_mask, bit, checked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !(0..32).contains(&bit) {
                return;
            }
            let current = raw_mask.trim().parse::<u32>().unwrap_or(0);
            let bit_value = 1u32 << bit;
            let new_mask = if checked {
                current | bit_value
            } else {
                current & !bit_value
            };
            let value = new_mask.to_string();
            let route = route.to_string();
            let component = component.to_string();
            let field_key = field_key.to_string();
            let target_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let needs_target = route != "project-settings";
                if needs_target && target_id.is_empty() {
                    return EditorCommandResult::no_op(
                        "no inspector target for layer-mask edit",
                        "edit-layer-mask-bit",
                        Vec::new(),
                    );
                }
                match route.as_str() {
                    "script" => {
                        service.set_node_script_field(&target_id, &component, &field_key, &value)
                    }
                    "asset" => service.set_asset_field(&target_id, &field_key, &value),
                    "project-settings" => {
                        let result = service.set_project_setting(&field_key, &value);
                        note_settings_apply_on_next_play(service, &result, playing_now);
                        result
                    }
                    _ => {
                        service.set_node_component_field(&target_id, &component, &field_key, &value)
                    }
                }
            });
        }
    });
}
