use acacia_editor::{
    asset_tree,
    presentation::assets::{self, FolderRow},
    state::{AssetEntry, EditorPanelSnapshot},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_theme as theme;
use acacia_ui_api::presentation::UICollectionKey;
use acacia_ui_api::{UIEvent, UIPointerButton, UIPropertyId};
use acacia_ui_controls::value_edit::{ValueContext, ValueEffect};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};
use acacia_window::WindowInputFrames;

use crate::{presentation, ui_event};

/// The folder pane's width bounds, as Slint's splitter clamps them.
const FOLDER_PANE: (f32, f32) = (120.0, 400.0);

#[derive(Clone)]
pub struct AssetBrowser {
    asset_ids: Vec<String>,
    /// The browser body's left edge, which the folder pane starts at.
    body: f32,
    folder_width: f32,
    /// Whether a press on the splitter is resizing the folder pane.
    splitting: bool,
    clear_focus: bool,
    zoom: crate::slider::Slider,
}

impl Default for AssetBrowser {
    fn default() -> Self {
        Self {
            asset_ids: Vec::new(),
            body: 0.0,
            folder_width: 150.0,
            splitting: false,
            clear_focus: false,
            zoom: crate::slider::Slider::new("asset-zoom"),
        }
    }
}

impl AssetBrowser {
    pub fn thumbnails(&self, doc: &Document<'_>, project: &str) -> Vec<crate::thumbnails::ThumbnailTarget> {
        let Some(clip) = crate::thumbnails::clip(doc, doc.get_element_by_id("asset-scroll").map(|el| el.entity()))
        else {
            return Vec::new();
        };
        let Some(view) = doc.get_element_by_id("assets") else {
            return Vec::new();
        };
        let canvas = doc.canvas();
        self.asset_ids
            .iter()
            .filter_map(|asset| {
                let key = UICollectionKey::Text(format!("asset:{asset}"));
                let image = doc.find_collection_item(&view, &key, "asset-thumbnail-image")?.entity();
                let container = doc.find_collection_item(&view, &key, "asset-thumbnail")?.entity();
                crate::thumbnails::shown(doc, &clip, container).then(|| crate::thumbnails::ThumbnailTarget {
                    canvas,
                    image,
                    container,
                    project: project.into(),
                    asset: asset.clone(),
                })
            })
            .collect()
    }

    pub fn observe(&mut self, doc: &Document<'_>, frames: &WindowInputFrames, session: &SessionHandle) -> bool {
        let body = presentation::element_rect_by_id(doc, "asset-body").map_or(0.0, |rect| rect.x);
        let mut changed = self.body != body;
        self.body = body;
        if let Some(effect) = self
            .zoom
            .observe(&zoom_context(&session.read().snapshot), doc, frames, |id| {
                doc.get_element_by_id(id).map(|el| el.entity())
            })
        {
            apply_zoom(effect, session);
            changed = true;
        }
        changed
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        self.splitting = false;
        let Some(effect) = self.zoom.cancel(&zoom_context(&session.read().snapshot)) else {
            return false;
        };
        apply_zoom(effect, session);
        true
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
        doc: &Document<'_>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if let Some(effect) = self.zoom.handle(event, &zoom_context(&session.read().snapshot)) {
            apply_zoom(effect, session);
            return Some(Ok(()));
        }
        match (event.authored_id(), event.event_type()) {
            ("asset-entry", "command") => {
                let key = ui_event::item_text_key(event)?.to_owned();
                return Some(crate::actions::result(session.command(move |session| {
                    if let Some(folder) = key.strip_prefix("folder:") {
                        session.set_asset_browser_folder(folder)
                    } else if let Some(asset) = key.strip_prefix("asset:") {
                        session.select_asset(asset)
                    } else {
                        unreachable!("asset browser row key")
                    }
                })?));
            }
            // One click anywhere on a folder row scopes the browser to it.
            (_, "click")
                if event
                    .as_pointer()
                    .is_some_and(|pointer| pointer.button == UIPointerButton::Primary)
                    && event
                        .collection_view()
                        .is_some_and(|view| Some(view) == doc.get_element_by_id("folders").map(|el| el.entity())) =>
            {
                let folder = ui_event::item_text_key(event)?.to_owned();
                if folder != session.read().snapshot.asset_browser_folder {
                    return Some(crate::actions::result(
                        session.command(move |session| session.set_asset_browser_folder(&folder))?,
                    ));
                }
            }
            ("asset-filter", "input") if event.subject() == UIPropertyId::TEXT.value() => {
                let text = ui_event::text(event)?.to_owned();
                session.with_session(move |session| session.presentation_mut().assets.filter = text)?;
            }
            // Escape empties the search and leaves it, as Slint's field does.
            ("asset-filter", "cancel") => {
                session.with_session(|session| session.presentation_mut().assets.filter.clear())?;
                self.clear_focus = true;
            }
            // The splitter sets the folder pane's width from the pointer on
            // press and through the drag, as Slint's does.
            ("asset-splitter", "pointercancel") => {
                self.splitting = false;
            }
            ("asset-splitter", kind) => {
                let pointer = event.as_pointer()?;
                match kind {
                    "pointerdown" if pointer.button == UIPointerButton::Primary => self.splitting = true,
                    "pointermove" if self.splitting => {}
                    "pointerup" => {
                        self.splitting = false;
                        return Some(Ok(()));
                    }
                    _ => return None,
                }
                self.folder_width = (pointer.client_x - self.body).clamp(FOLDER_PANE.0, FOLDER_PANE.1);
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn publish(&mut self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, collections: &mut UICollectionRows) {
        let view = &snapshot.presentation.assets;
        presentation::text(doc, "asset-filter", &view.filter);
        let path = assets::selected_asset(snapshot)
            .map(|asset| asset.path.clone())
            .unwrap_or_else(|| {
                if snapshot.asset_browser_folder.is_empty() {
                    "Assets".into()
                } else {
                    format!("Assets/{}", snapshot.asset_browser_folder)
                }
            });
        presentation::text(doc, "asset-path", &path);
        self.zoom.publish(doc, &zoom_context(snapshot));
        presentation::number(doc, "folders-w", f64::from(self.folder_width));
        presentation::number(
            doc,
            "asset-splitter-x",
            f64::from(self.folder_width - theme::SPLITTER_HIT_SIZE / 2.0),
        );
        let zoom = view.zoom();
        let preview = theme::ASSET_TILE_PREVIEW * zoom;
        presentation::number(doc, "asset-tile-w", f64::from(theme::ASSET_TILE_W * zoom));
        presentation::number(
            doc,
            "asset-tile-h",
            f64::from(preview + 2.0 * theme::SPACING_TIGHT + theme::ASSET_TILE_CAPTION_BLOCK),
        );
        presentation::number(doc, "asset-thumbnail-h", f64::from(preview));
        if std::mem::take(&mut self.clear_focus) {
            let _ = doc.clear_focus();
        }
        collections.publish(
            doc,
            "folders",
            asset_tree::folder_tree(&snapshot.assets)
                .iter()
                .map(|node| {
                    let row = assets::folder_row(node, &snapshot.asset_browser_folder);
                    UICollectionRow::new(&row.path)
                        .text("name", &row.name)
                        .number("depth", f64::from(row.depth.clamp(0, 16)))
                        .text("fill", if row.selected { "selected" } else { "" })
                        .text("count", count(&row))
                })
                .collect(),
        );
        let list = view.is_list();
        // A search lists matching assets alone; otherwise the folder's own
        // subfolders lead, as Slint's content pane shows them.
        let folders = if view.filter.trim().is_empty() {
            assets::child_folder_nodes(&snapshot.assets, &snapshot.asset_browser_folder)
        } else {
            Vec::new()
        };
        let mut records = folders
            .iter()
            .map(|node| {
                let row = assets::folder_row(node, "");
                let key = format!("folder:{}", row.path);
                let count = count(&row);
                let tooltip = if count.is_empty() { "Folder" } else { &count };
                UICollectionRow::new(key)
                    .text("name", &row.name)
                    .text("class", "folder")
                    .text("icon", "folder")
                    .text("kind", "Folder")
                    .text("state", &count)
                    .text("path", &row.path)
                    .text("tooltip", if list { "" } else { tooltip })
            })
            .collect::<Vec<_>>();
        self.asset_ids.clear();
        records.extend(
            assets::filtered_assets_in_folder(&snapshot.assets, &snapshot.asset_browser_folder, &view.filter)
                .into_iter()
                .map(|asset| {
                    self.asset_ids.push(asset.id.clone());
                    let key = format!("asset:{}", asset.id);
                    asset_record(key, asset, snapshot, list)
                }),
        );
        collections.publish(doc, "assets", records);
        if let Some(content) = doc.get_element_by_id("assets") {
            let _ = content.class_list().toggle("asset-list", Some(list));
        }
    }
}

fn asset_record(key: String, asset: &AssetEntry, snapshot: &EditorPanelSnapshot, list: bool) -> UICollectionRow {
    let state = assets::asset_state_label(&asset.lifecycle_state);
    let selected = !snapshot.selected_asset_id.is_empty() && asset.id == snapshot.selected_asset_id;
    UICollectionRow::new(key)
        .text("name", &asset.name)
        .text("class", if selected { "selected" } else { "" })
        .text("icon", assets::asset_icon(asset))
        .text("kind", &asset.kind)
        .text("state", state)
        .text("path", &asset.path)
        .text(
            "tooltip",
            if list {
                asset.name.clone()
            } else {
                format!("{} ({} / {state})", asset.name, asset.kind)
            },
        )
}

/// A folder's own asset count, as Slint words it, or nothing for none.
fn count(row: &FolderRow) -> String {
    match row.asset_count {
        count if count <= 0 => String::new(),
        1 => "1 asset".into(),
        count => format!("{count} assets"),
    }
}

fn zoom_context(snapshot: &EditorPanelSnapshot) -> ValueContext<'_> {
    ValueContext {
        value: snapshot.presentation.assets.zoom(),
        minimum: 0.7,
        maximum: 2.0,
        target: &snapshot.project_path,
    }
}

fn apply_zoom(effect: ValueEffect, session: &SessionHandle) {
    if let Some(value) = effect.commit.or(effect.moved) {
        session.with_session(move |session| session.presentation_mut().assets.set_zoom(value));
    }
}
