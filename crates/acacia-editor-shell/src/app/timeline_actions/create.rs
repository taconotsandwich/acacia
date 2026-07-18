use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{asset_id_for_path, reveal_created_asset, run_command};
use super::super::project_paths::unique_asset_stem;

pub(super) fn wire_timeline_create_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_create_timeline({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_timeline() {
                tracing::warn!("Timeline creation is unavailable: acacia-timeline is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "timelines", "Timeline");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_timeline(&name, 5.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "timelines", &asset_id)
            });
        }
    });
}
