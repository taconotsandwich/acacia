use acacia_editor::state::{EditorPanelSnapshot, ToolIcon};
use acacia_ui::script::{
    UiCollectionRow, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId};

use crate::{
    collection_elements::CollectionElements,
    elements::Elements,
    thumbnails::{ThumbnailTarget, clip, shown},
};

#[derive(Clone, Default)]
pub(crate) struct DeclaredTools {
    items: CollectionElements,
    icons: Vec<(String, String)>,
}

impl DeclaredTools {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        view: i32,
        rows: &mut UiCollectionRows,
        elements: &Elements,
    ) {
        let dimension = snapshot.tool_dimension(view);
        let tools: Vec<_> = snapshot
            .tools
            .entries()
            .iter()
            .filter(|tool| tool.id.builtin().is_none())
            .filter(|tool| tool.supports_dimension(dimension))
            .collect();
        let changed = rows.publish(
            commands,
            document,
            "viewport-declared-tools",
            tools
                .iter()
                .map(|tool| {
                    UiCollectionRow::new(tool.id.as_str())
                        .text("label", &tool.display_name)
                        .text(
                            "builtin-icon",
                            match &tool.icon {
                                ToolIcon::Builtin(name) => name.as_str(),
                                _ => "",
                            },
                        )
                        .flag("builtin", matches!(tool.icon, ToolIcon::Builtin(_)))
                        .flag("asset", !matches!(tool.icon, ToolIcon::Builtin(_)))
                        .text(
                            "state",
                            if snapshot.active_tool == tool.id {
                                "active"
                            } else {
                                ""
                            },
                        )
                        .flag("enabled", !snapshot.play_session_state.is_active())
                })
                .collect(),
        );
        crate::presentation::flag(
            commands,
            document,
            "viewport-has-declared-tools",
            !tools.is_empty(),
        );
        self.icons = tools
            .iter()
            .filter_map(|tool| {
                let asset = match &tool.icon {
                    ToolIcon::Asset(path) => snapshot
                        .assets
                        .iter()
                        .find(|asset| asset.path == *path)
                        .map_or_else(|| path.clone(), |asset| asset.id.clone()),
                    ToolIcon::Embedded { path, .. } => path.clone(),
                    ToolIcon::Builtin(_) | ToolIcon::Default => return None,
                };
                Some((tool.id.as_str().to_owned(), asset))
            })
            .collect();
        let Some(collection) = elements.get("viewport-declared-tools") else {
            return;
        };
        self.items.retain(commands, |slot, _, _| {
            tools.iter().any(|tool| {
                slot.strip_prefix("image:")
                    .or_else(|| slot.strip_prefix("button:"))
                    == Some(tool.id.as_str())
            })
        });
        for tool in tools {
            for (kind, local) in [("image", "declared-tool-icon"), ("button", "declared-tool")] {
                self.items.request(
                    commands,
                    collection,
                    format!("{kind}:{}", tool.id.as_str()),
                    tool.id.as_str(),
                    local,
                    changed,
                );
            }
        }
    }

    pub fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        project: &str,
    ) -> Vec<ThumbnailTarget> {
        let Some(clip) = clip(snapshot, elements.get("world-input")) else {
            return Vec::new();
        };
        self.icons
            .iter()
            .filter_map(|(tool, asset)| {
                let image = self.items.get(&format!("image:{tool}"))?;
                let container = self.items.get(&format!("button:{tool}"))?;
                shown(snapshot, &clip, container).then(|| ThumbnailTarget {
                    canvas,
                    image,
                    container,
                    project: project.into(),
                    asset: asset.clone(),
                })
            })
            .collect()
    }
}
