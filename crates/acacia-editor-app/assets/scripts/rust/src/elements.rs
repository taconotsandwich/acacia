use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ui_api::{UICommandId, UICommandResultValueData, UIDocumentInstanceId};
use acacia_ui_script::{UIPresentationCommands, UIPresentationSnapshot};

pub(crate) fn wire_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

#[derive(Clone, Default)]
pub struct Elements {
    document: Option<(UIDocumentInstanceId, u32)>,
    pending: Vec<(&'static str, UICommandId)>,
    resolved: BTreeMap<&'static str, Entity>,
}

impl Elements {
    pub fn get(&self, name: &str) -> Option<Entity> {
        self.resolved.get(name).copied()
    }

    pub fn poll(&mut self, snapshot: &UIPresentationSnapshot) -> Vec<Entity> {
        let mut found = Vec::new();
        self.pending.retain(|(name, command)| {
            let Some(result) = snapshot.result(*command) else {
                return true;
            };
            if let Ok(UICommandResultValueData::Element(bits)) = result.value.data() {
                let element = wire_to_entity(bits);
                self.resolved.insert(name, element);
                found.push(element);
            }
            false
        });
        found
    }

    pub fn mount(&mut self, document: UIDocumentInstanceId, generation: u32, commands: &mut UIPresentationCommands) {
        if self.document == Some((document, generation)) {
            return;
        }
        self.document = Some((document, generation));
        self.pending.clear();
        for element in self.resolved.values() {
            commands.release_access(*element);
        }
        self.resolved.clear();
        for name in [
            "editor",
            "top-bar",
            "new-project-dialog",
            "command-palette-dialog",
            "hierarchy",
            "folders",
            "assets",
            "asset-body",
            "asset-splitter",
            "asset-scroll",
            "asset-context",
            "asset-context-create",
            "asset-context-data",
            "asset-context-view",
            "asset-structure",
            "structure-menu",
            "structure-add-menu",
            "hierarchy-menu",
            "hierarchy-create-menu",
            "asset-preview-input",
            "asset-preview-surface",
            "asset-preview-overlay",
            "ui-designer-stage",
            "ui-designer-canvas-frame",
            "ui-designer-canvas",
            "ui-designer-overlay",
            "ui-designer-hover",
            "ui-designer-drop",
            "ui-designer-selection",
            "ui-designer-handle-nw",
            "ui-designer-handle-n",
            "ui-designer-handle-ne",
            "ui-designer-handle-e",
            "ui-designer-handle-se",
            "ui-designer-handle-s",
            "ui-designer-handle-sw",
            "ui-designer-handle-w",
            "asset-zoom",
            "asset-zoom-host",
            "asset-zoom-input",
            "field-options",
            "field-picker-popup",
            "field-enum-select",
            "picker-filter",
            "component-picker-popup",
            "component-filter",
            "component-options",
            "inspector-fields",
            "inspector-component-menu",
            "inspector-overrides-menu",
            "inspector-more",
            "inspector-more-menu",
            "logs",
            "console-command",
            "tasks",
            "profiler-frames",
            "profiler-phases",
            "profiler-spans",
            "build-target",
            "build-target-popup",
            "timeline-ruler",
            "timeline-lane-content",
            "timeline-tracks",
            "timeline-ticks",
            "timeline-clips",
            "timeline-key-marks",
            "timeline-marker-marks",
            "timeline-marker",
            "timeline-playhead-line",
            "animation-ruler",
            "animation-scrub",
            "animation-lane-scrub",
            "animation-lanes",
            "animation-keys",
            "animation-marker",
            "animation-playhead-line",
            "animation-middle-tick",
            "animation-middle-line",
            "animation-preview-image",
            "animation-preview-sprite",
            "graph-canvas",
            "graph-guides",
            "graph-menu-anchor",
            "graph-create-popup",
            "graph-create-filter",
            "graph-create-options",
            "graph-enum-popup",
            "graph-debug-target",
            "graph-debug-target-popup",
            "graph-context",
            "graph-surface",
            "graph-grid",
            "graph-backdrops",
            "graph-wires",
            "graph-items",
            "graph-minimap",
            "graph-minimap-nodes",
            "graph-minimap-viewport",
            "graph-marquee",
            "graph-point-plane",
            "graph-plane-points",
            "world-surface",
            "world-overlay",
            "world-input",
            "viewport-declared-tools",
            "viewport-overlays",
            "game-stage",
            "game-input",
            "game-surface",
            "game-scale",
            "game-profile",
            "game-profile-popup",
            "game-profile-options",
            "game-custom-popup",
            "game-custom-label",
            "dock-area",
            "dock-leaves",
            "dock-tabs",
            "dock-extensions",
            "dock-splitters",
            "dock-drop",
            "dock-avatar",
            "command-palette-input",
            "command-palette-results",
            "project-switcher",
            "project-switcher-menu",
            "menu-file",
            "menu-world",
            "menu-recent",
            "menu-edit",
            "menu-play",
            "menu-window",
            "menu-overlays",
            "menu-managed",
            "menu-node",
            "menu-node-create",
            "menu-assets",
            "menu-asset-create",
            "menu-data-assets",
        ]
        .into_iter()
        .chain(crate::menus::model::BAR_SLOTS)
        .chain(crate::menus::model::SUBMENU_SLOTS)
        .chain(crate::dock::PANEL_ELEMENTS.into_iter().map(|(_, element)| element))
        {
            self.pending.push((name, commands.find_element(document, name)));
        }
    }
}
