use acacia_editor::{
    asset_tree,
    presentation::assets::{self, FolderRow},
    state::{AssetEntry, EditorPanelSnapshot},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_theme as theme;
use acacia_ui::script::{
    UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands,
    UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiLengthPercentage,
    UiPointerButton, UiStyleValue, UiStyleValueData,
};
use acacia_ui_controls::value_edit::{ValueContext, ValueEffect};
use acacia_window::WindowInputFrames;

use crate::{
    collection_elements::{CollectionElements, SetStyle},
    elements::Elements,
    presentation,
};

/// The folder pane's width bounds, as Slint's splitter clamps them.
const FOLDER_PANE: (f32, f32) = (120.0, 400.0);

#[derive(Clone)]
pub struct AssetBrowser {
    document: Option<(UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    /// The browser body's left edge, which the folder pane starts at.
    body: f32,
    folder_width: f32,
    /// Whether a press on the splitter is resizing the folder pane.
    splitting: bool,
    clear_focus: Option<u64>,
    zoom: crate::slider::Slider,
}

impl Default for AssetBrowser {
    fn default() -> Self {
        Self {
            document: None,
            items: CollectionElements::default(),
            body: 0.0,
            folder_width: 150.0,
            splitting: false,
            clear_focus: None,
            zoom: crate::slider::Slider::new("asset-zoom"),
        }
    }
}

impl AssetBrowser {
    pub fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        project: &str,
    ) -> Vec<crate::thumbnails::ThumbnailTarget> {
        let Some(view) = elements
            .get("asset-scroll")
            .and_then(|id| snapshot.element(id))
        else {
            return Vec::new();
        };
        let Some(clip) = view.rect.get().filter(|_| view.visible.get()) else {
            return Vec::new();
        };
        self.items
            .iter()
            .filter_map(|(slot, image)| {
                let asset = slot.strip_prefix("image:asset:")?;
                let container = self.items.get(&format!("preview:asset:{asset}"))?;
                let record = snapshot.element(container)?;
                let rect = record.rect.get().filter(|_| record.visible.get())?;
                (rect.width.get() > 0.0
                    && rect.height.get() > 0.0
                    && rect.x < clip.x + clip.width.get()
                    && rect.x + rect.width.get() > clip.x
                    && rect.y < clip.y + clip.height.get()
                    && rect.y + rect.height.get() > clip.y)
                    .then(|| crate::thumbnails::ThumbnailTarget {
                        canvas,
                        image,
                        container,
                        project: project.into(),
                        asset: asset.into(),
                    })
            })
            .collect()
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        session: &SessionHandle,
    ) -> bool {
        let body = elements
            .get("asset-body")
            .and_then(|element| snapshot.element(element))
            .and_then(|element| element.rect.get())
            .map_or(0.0, |rect| rect.x);
        let mut changed = self.body != body;
        self.body = body;
        if let Some(effect) = self.zoom.observe(
            &zoom_context(&session.read().snapshot),
            snapshot,
            frames,
            |id| elements.get(id),
        ) {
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
        event: &UiActionEvent,
        session: &SessionHandle,
        elements: &Elements,
        now: f64,
    ) -> Option<Result<(), String>> {
        if let Some(effect) = self
            .zoom
            .handle(event, &zoom_context(&session.read().snapshot), now)
        {
            apply_zoom(effect, session);
            return Some(Ok(()));
        }
        match (event.authored_id(), event.kind(), event.payload()) {
            ("asset-entry", UiActionKind::Command, _) => {
                let key = event.item_text_key()?.to_owned();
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
            (_, UiActionKind::Click, Some(UiActionPayloadData::Pointer(pointer)))
                if pointer.button == UiPointerButton::Primary
                    && event
                        .action
                        .collection_view
                        .get()
                        .is_some_and(|view| Some(view) == elements.get("folders")) =>
            {
                let folder = event.item_text_key()?.to_owned();
                if folder != session.read().snapshot.asset_browser_folder {
                    return Some(crate::actions::result(session.command(move |session| {
                        session.set_asset_browser_folder(&folder)
                    })?));
                }
            }
            ("asset-filter", UiActionKind::TextChanged, _) => {
                let text = event.text()?.to_owned();
                session
                    .with_session(move |session| session.presentation_mut().assets.filter = text)?;
            }
            // Escape empties the search and leaves it, as Slint's field does.
            ("asset-filter", UiActionKind::Cancel, _) => {
                session.with_session(|session| session.presentation_mut().assets.filter.clear())?;
                self.clear_focus = Some(event.window());
            }
            // The splitter sets the folder pane's width from the pointer on
            // press and through the drag, as Slint's does.
            ("asset-splitter", kind, Some(UiActionPayloadData::Pointer(pointer))) => {
                match kind {
                    UiActionKind::PointerDown if pointer.button == UiPointerButton::Primary => {
                        self.splitting = true
                    }
                    UiActionKind::PointerMove if self.splitting => {}
                    UiActionKind::PointerUp | UiActionKind::PointerCancel => {
                        self.splitting = false;
                        return Some(Ok(()));
                    }
                    _ => return None,
                }
                self.folder_width =
                    (pointer.window_x - self.body).clamp(FOLDER_PANE.0, FOLDER_PANE.1);
            }
            ("asset-splitter", UiActionKind::PointerCancel | UiActionKind::Unmounted, _) => {
                self.splitting = false;
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        let view = &snapshot.presentation.assets;
        presentation::text(commands, document, "asset-filter", &view.filter);
        let path = assets::selected_asset(snapshot)
            .map(|asset| asset.path.clone())
            .unwrap_or_else(|| {
                if snapshot.asset_browser_folder.is_empty() {
                    "Assets".into()
                } else {
                    format!("Assets/{}", snapshot.asset_browser_folder)
                }
            });
        presentation::text(commands, document, "asset-path", &path);
        self.zoom
            .publish(commands, document, &zoom_context(snapshot), elements);
        for (name, property, value) in [
            ("folders", "width", self.folder_width),
            (
                "asset-splitter",
                "left",
                self.folder_width - theme::SPLITTER_HIT_SIZE / 2.0,
            ),
        ] {
            if let Some(element) = elements.get(name) {
                style(commands, element, property, UiLengthPercentage::px(value));
            }
        }
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
        collections.publish(
            commands,
            document,
            "folders",
            asset_tree::folder_tree(&snapshot.assets)
                .iter()
                .map(|node| {
                    let row = assets::folder_row(node, &snapshot.asset_browser_folder);
                    UiCollectionRow::new(&row.path)
                        .text("name", &row.name)
                        .text("indent", format!("depth-{}", row.depth.clamp(0, 16)))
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
        let mut keys = Vec::new();
        let mut records = folders
            .iter()
            .map(|node| {
                let row = assets::folder_row(node, "");
                let key = format!("folder:{}", row.path);
                keys.push(key.clone());
                let count = count(&row);
                let tooltip = if count.is_empty() { "Folder" } else { &count };
                UiCollectionRow::new(key)
                    .text("name", &row.name)
                    .text("class", "folder")
                    .text("icon", "folder")
                    .text("kind", "Folder")
                    .text("state", &count)
                    .text("path", &row.path)
                    .text("tooltip", if list { "" } else { tooltip })
                    .text("list-tooltip", "")
            })
            .collect::<Vec<_>>();
        records.extend(
            assets::filtered_assets_in_folder(
                &snapshot.assets,
                &snapshot.asset_browser_folder,
                &view.filter,
            )
            .into_iter()
            .map(|asset| {
                let key = format!("asset:{}", asset.id);
                keys.push(key.clone());
                asset_record(key, asset, snapshot, list)
            }),
        );
        let changed = collections.publish(commands, document, "assets", records);
        if let Some(content) = elements.get("assets") {
            commands.set_class(content, "asset-list", list);
            for key in &keys {
                for (slot, local) in [
                    ("tile", "asset-entry"),
                    ("preview", "asset-thumbnail"),
                    ("image", "asset-thumbnail-image"),
                ] {
                    self.items.request(
                        commands,
                        content,
                        format!("{slot}:{key}"),
                        key,
                        local,
                        changed,
                    );
                }
            }
        }
        let zoom = view.zoom();
        self.items.retain(commands, |slot, element, commands| {
            let Some((kind, key)) = slot.split_once(':') else {
                return false;
            };
            if !keys.iter().any(|known| known == key) {
                return false;
            }
            let preview = theme::ASSET_TILE_PREVIEW * zoom;
            let (width, height) = match (kind, list) {
                ("image", _) => return true,
                ("tile", true) => (
                    UiLengthPercentage::percent(100.0),
                    theme::ASSET_GRID_ROW_HEIGHT,
                ),
                ("tile", false) => (
                    UiLengthPercentage::px(theme::ASSET_TILE_W * zoom),
                    preview + 2.0 * theme::SPACING_TIGHT + theme::ASSET_TILE_CAPTION_BLOCK,
                ),
                // A list row's folder glyph sits in an icon-sized box, an
                // asset's in the list thumbnail's.
                (_, true) => {
                    let size = if key.starts_with("folder:") {
                        theme::ICON_SIZE
                    } else {
                        theme::ASSET_LIST_THUMB_SIZE
                    };
                    (UiLengthPercentage::px(size), size)
                }
                (_, false) => (UiLengthPercentage::percent(100.0), preview),
            };
            style(commands, element, "width", width);
            style(commands, element, "height", UiLengthPercentage::px(height));
            true
        });
    }
}

fn asset_record(
    key: String,
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    list: bool,
) -> UiCollectionRow {
    let state = assets::asset_state_label(&asset.lifecycle_state);
    let selected = !snapshot.selected_asset_id.is_empty() && asset.id == snapshot.selected_asset_id;
    UiCollectionRow::new(key)
        .text("name", &asset.name)
        .text("class", if selected { "selected" } else { "" })
        .text("icon", assets::asset_icon(asset))
        .text("kind", &asset.kind)
        .text("state", state)
        .text("path", &asset.path)
        .text(
            "tooltip",
            if list {
                String::new()
            } else {
                format!("{} ({} / {state})", asset.name, asset.kind)
            },
        )
        .text("list-tooltip", if list { asset.name.as_str() } else { "" })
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

fn style(
    commands: &mut impl SetStyle,
    element: UiElementId,
    property: &str,
    value: UiLengthPercentage,
) {
    commands.set_style(
        element,
        acacia_ui::longhand_id(property).unwrap(),
        UiStyleValue::new(UiStyleValueData::LengthPercentage(value)),
    );
}
