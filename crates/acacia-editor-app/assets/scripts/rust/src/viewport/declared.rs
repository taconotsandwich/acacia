use acacia_editor::state::{EditorPanelSnapshot, ToolIcon};
use acacia_ui_api::presentation::UICollectionKey;
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::thumbnails::{ThumbnailTarget, clip, shown};

#[derive(Clone, Default)]
pub(crate) struct DeclaredTools {
    icons: Vec<(String, String)>,
}

impl DeclaredTools {
    pub fn publish(
        &mut self,
        doc: &Document<'_>,
        snapshot: &EditorPanelSnapshot,
        view: i32,
        rows: &mut UICollectionRows,
    ) {
        let dimension = snapshot.tool_dimension(view);
        let tools: Vec<_> = snapshot
            .tools
            .entries()
            .iter()
            .filter(|tool| tool.id.builtin().is_none())
            .filter(|tool| tool.supports_dimension(dimension))
            .collect();
        rows.publish(
            doc,
            "viewport-declared-tools",
            tools
                .iter()
                .map(|tool| {
                    UICollectionRow::new(tool.id.as_str())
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
                        .text("state", if snapshot.active_tool == tool.id { "active" } else { "" })
                        .flag("enabled", !snapshot.play_session_state.is_active())
                })
                .collect(),
        );
        crate::presentation::flag(doc, "viewport-has-declared-tools", !tools.is_empty());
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
    }

    pub fn thumbnails(&self, doc: &Document<'_>, project: &str) -> Vec<ThumbnailTarget> {
        let Some(clip) = clip(doc, doc.get_element_by_id("world-input").map(|el| el.entity())) else {
            return Vec::new();
        };
        let Some(view) = doc.get_element_by_id("viewport-declared-tools") else {
            return Vec::new();
        };
        let canvas = doc.canvas();
        self.icons
            .iter()
            .filter_map(|(tool, asset)| {
                let key = UICollectionKey::Text(tool.clone());
                let image = doc.find_collection_item(&view, &key, "declared-tool-icon")?.entity();
                let container = doc.find_collection_item(&view, &key, "declared-tool")?.entity();
                shown(doc, &clip, container).then(|| ThumbnailTarget {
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
