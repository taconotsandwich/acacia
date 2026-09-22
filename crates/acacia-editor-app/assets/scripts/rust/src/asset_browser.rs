use acacia_editor::{asset_tree, presentation::assets, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    arena_slice, arena_str, UiActionEvent, UiCollectionRow, UiCollectionRows,
    UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiBindingId, UiDocumentInstanceId, UiElementId,
    UiLengthPercentage, UiStyleValue, UiStyleValueData, UiValue, UiValueData,
};
use acacia_ui_controls::value_edit::{ValueContext, ValueEffect};
use acacia_window::WindowInputFrames;

use crate::{collection_elements::CollectionElements, elements::Elements, presentation};

#[derive(Clone)]
pub struct AssetBrowser {
    document: Option<(UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    folder_tree: Option<UiElementId>,
    width: f32,
    folder_width: f32,
    zoom: crate::slider::Slider,
}

impl Default for AssetBrowser {
    fn default() -> Self {
        Self {
            document: None,
            items: CollectionElements::default(),
            folder_tree: None,
            width: 0.0,
            folder_width: 150.0,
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
        let width = elements
            .get("asset-split")
            .and_then(|element| snapshot.element(element))
            .and_then(|element| element.rect.get())
            .map_or(0.0, |rect| rect.width.get());
        let mut changed = self.width != width;
        self.width = width;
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
            ("asset-filter", UiActionKind::TextChanged, _) => {
                let text = event.text()?.to_owned();
                session
                    .with_session(move |session| session.presentation_mut().assets.filter = text)?;
            }
            ("asset-filter", UiActionKind::Cancel, _) => {
                session.with_session(|session| session.presentation_mut().assets.filter.clear())?;
            }
            (
                "asset-split",
                UiActionKind::ValueChanged,
                Some(UiActionPayloadData::Value(value)),
            ) => {
                let UiValueData::Number(value) = value.data().ok()? else {
                    return None;
                };
                self.folder_width =
                    ((self.width - 6.0).max(0.0) * value as f32).clamp(120.0, 400.0);
            }
            (
                "folders",
                UiActionKind::SelectionChanged,
                Some(UiActionPayloadData::Selection(selection)),
            ) => {
                let keys = arena_slice(event.arena(), selection.selected_keys)?;
                let folder = arena_str(event.arena(), keys.first()?.text)?.to_owned();
                if folder != session.read().snapshot.asset_browser_folder {
                    return Some(crate::actions::result(session.command(move |session| {
                        session.set_asset_browser_folder(&folder)
                    })?));
                }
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
        if self.width > 6.0 {
            commands.set_binding(
                document,
                UiBindingId::from_name("asset-split"),
                UiValue::number(f64::from(
                    (self.folder_width / (self.width - 6.0)).clamp(0.0, 1.0),
                )),
            );
        }
        let folders = asset_tree::folder_tree(&snapshot.assets);
        let changed = collections.publish(
            commands,
            document,
            "folders",
            folders
                .iter()
                .map(|folder| {
                    UiCollectionRow::new(&folder.path)
                        .parent(
                            (!folder.path.is_empty())
                                .then(|| asset_tree::asset_parent_folder(&folder.path)),
                        )
                        .text(
                            "name",
                            if folder.path.is_empty() {
                                "Assets"
                            } else {
                                &folder.name
                            },
                        )
                        .text(
                            "count",
                            if folder.asset_count == 0 {
                                String::new()
                            } else {
                                folder.asset_count.to_string()
                            },
                        )
                })
                .collect(),
        );
        if let Some(tree) = elements.get("folders") {
            if changed || self.folder_tree != Some(tree) {
                for folder in folders.iter().filter(|folder| folder.has_children) {
                    let key = commands.text_key(&folder.path);
                    commands.try_set_tree_expanded(tree, key, true);
                }
                self.folder_tree = Some(tree);
            }
            let key = commands.text_key(&snapshot.asset_browser_folder);
            commands.set_selected_key(tree, Some(key));
        }
        let mut keys = Vec::new();
        let mut records =
            assets::child_folder_nodes(&snapshot.assets, &snapshot.asset_browser_folder)
                .into_iter()
                .map(|folder| {
                    let key = format!("folder:{}", folder.path);
                    keys.push(key.clone());
                    UiCollectionRow::new(key)
                        .text("name", folder.name)
                        .text("class", "folder")
                        .text("icon", "folder")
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
                UiCollectionRow::new(key)
                    .text("name", &asset.name)
                    .text(
                        "class",
                        if asset.id == snapshot.selected_asset_id {
                            "selected"
                        } else {
                            ""
                        },
                    )
                    .text("icon", assets::asset_icon(asset))
            }),
        );
        let changed = collections.publish(commands, document, "assets", records);
        if let Some(content) = elements.get("assets") {
            commands.set_class(content, "asset-list", view.is_list());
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
        self.items.retain(commands, |slot, element, commands| {
            let Some((kind, key)) = slot.split_once(':') else {
                return false;
            };
            if !keys.iter().any(|known| known == key) {
                return false;
            }
            if kind == "image" {
                return true;
            }
            let preview = acacia_editor_theme::ASSET_TILE_PREVIEW * view.zoom();
            let (width, height) = if kind == "tile" {
                if view.is_list() {
                    (
                        UiLengthPercentage::percent(100.0),
                        acacia_editor_theme::ROW_HEIGHT,
                    )
                } else {
                    (
                        UiLengthPercentage::px(acacia_editor_theme::ASSET_TILE_W * view.zoom()),
                        preview
                            + 2.0 * acacia_editor_theme::SPACING_TIGHT
                            + acacia_editor_theme::ASSET_TILE_CAPTION_BLOCK,
                    )
                }
            } else if view.is_list() {
                (
                    UiLengthPercentage::px(acacia_editor_theme::ICON_SIZE),
                    acacia_editor_theme::ICON_SIZE,
                )
            } else {
                (UiLengthPercentage::percent(100.0), preview)
            };
            style(commands, element, "width", width);
            style(commands, element, "height", UiLengthPercentage::px(height));
            true
        });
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
    commands: &mut UiPresentationCommands,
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
