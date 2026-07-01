use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
use super::{apply_refresh, request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_ui_document_inspector_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_select_ui_element({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            bridge.set_ui_document_selected_asset_id(asset);
            bridge.set_ui_document_selected_element_id(element);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_edit_ui_element_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_element_field(&asset, &element, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, href, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            let asset = asset.to_string();
            let href = href.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_stylesheet_field(&asset, &href, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_style_property({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, property, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let property = property.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_style_property(&asset, &element, &property, &value)
            });
        }
    });

    bridge.on_edit_node_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, node, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(node.clone());
            let asset = asset.to_string();
            let node = node.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_node_asset_node_field(&asset, &node, &field, &value)
            });
        }
    });

    bridge.on_edit_css_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(field.clone());
            let asset = asset.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_css_stylesheet_field(&asset, &field, &value)
            });
        }
    });

    bridge.on_insert_ui_template({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, parent, template| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let asset_id = asset.to_string();
            let parent_id = parent.to_string();
            let template_key = template.to_string();
            let (result, inserted_id) = {
                let mut host = host.borrow_mut();
                host.service_mut()
                    .insert_ui_document_template(&asset_id, &parent_id, &template_key)
            };
            if result.is_success() {
                if let Some(inserted_id) = inserted_id {
                    bridge.set_ui_document_selected_asset_id(SharedString::from(asset_id.as_str()));
                    bridge.set_ui_document_selected_element_id(SharedString::from(
                        inserted_id.as_str(),
                    ));
                    bridge.set_asset_structure_selected_asset_id(SharedString::from(
                        asset_id.as_str(),
                    ));
                    bridge
                        .set_asset_structure_selected_id(SharedString::from(inserted_id.as_str()));
                }
            }
            apply_refresh(&window, &host, &result.refresh_hints);
        }
    });

    bridge.on_prepare_ui_document_authoring({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset.to_string();
            run_command(&host, &window, move |service| {
                service.prepare_ui_document_authoring_ids(&asset_id)
            });
        }
    });

    bridge.on_toggle_ui_document_section({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_section_collapsed(!bridge.get_ui_document_section_collapsed());
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });
}
