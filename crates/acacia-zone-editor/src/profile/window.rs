//! Dockable `Zone Profile` editor window for inspecting and validating opened profile assets.

use std::path::{Path, PathBuf};

use acacia_editor_rs::ui::presentation::{UiCollectionField, UiCollectionKey, UiCollectionRecord};
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

use super::document::ZoneProfileDocument;
use super::schema::ZoneSchemaCatalog;

const DOCUMENT: &str = "package://acacia-core/zone/profile.html";
const SUMMARY_ID: &str = "zone-profile-summary";
const DIAGNOSTICS_COLLECTION: &str = "zone-profile-diagnostics";
const BLOCKS_COLLECTION: &str = "zone-profile-blocks";

acacia_editor_rs::package_asset!("zone/profile.html");

/// Snapshot model driving [`ZoneProfileWindow`] cleanly outside GUI tests as well.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoneProfileWindowModel {
    pub asset_id: String,
    pub path: String,
    pub summary: String,
    pub block_rows: Vec<(String, String, bool)>,
    pub diagnostics: Vec<String>,
}

impl ZoneProfileWindowModel {
    /// Loads and evaluates the `.acaciadata` zone profile at `source_file`.
    pub fn load(project_dir: &Path, asset_id: &str, path: &str, source_file: &Path) -> Self {
        let catalog = ZoneSchemaCatalog::discover(Some(project_dir));
        let mut diagnostics = catalog.diagnostics.clone();
        let text = match std::fs::read_to_string(source_file) {
            Ok(text) => text,
            Err(error) => {
                diagnostics.push(format!("Read error: {error}"));
                return Self {
                    asset_id: asset_id.to_string(),
                    path: path.to_string(),
                    summary: format!("Failed to read {path}"),
                    block_rows: Vec::new(),
                    diagnostics,
                };
            }
        };
        let document = match ZoneProfileDocument::parse(&text, &catalog) {
            Ok(doc) => doc,
            Err(error) => {
                diagnostics.push(format!("Parse error: {error}"));
                return Self {
                    asset_id: asset_id.to_string(),
                    path: path.to_string(),
                    summary: format!("Invalid zone profile {path}"),
                    block_rows: Vec::new(),
                    diagnostics,
                };
            }
        };
        diagnostics.extend(document.diagnostics.iter().cloned());
        let block_rows = document
            .blocks
            .iter()
            .map(|block| {
                let overridden_count = block.fields.iter().filter(|f| f.overrides).count();
                let detail = if block.known {
                    format!("{overridden_count}/{} fields overridden", block.fields.len())
                } else {
                    "Unresolved type (preserved losslessly)".to_string()
                };
                (block.type_name.clone(), detail, block.known)
            })
            .collect();
        let summary = format!(
            "{path} — {} override blocks ({} catalog schemas)",
            document.blocks.len(),
            catalog.entries.len()
        );
        Self {
            asset_id: asset_id.to_string(),
            path: path.to_string(),
            summary,
            block_rows,
            diagnostics,
        }
    }
}

/// Interactive window opened when double-clicking a `acacia.zone.zoneprofile` asset.
#[derive(Default)]
pub struct ZoneProfileWindow {
    gui: Option<EditorGui<Self>>,
    asset_id: String,
    asset_path: String,
    project_root: Option<PathBuf>,
}

#[editor_window(
    id = "acacia.zone.profile",
    title = "Zone Profile",
    category = "Zone",
    opens = [("acacia.zone.zoneprofile", "acaciadata", 0)]
)]
impl EditorWindow for ZoneProfileWindow {
    fn on_enable(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Ok(context) = EditorContext::current() {
            self.project_root = context.project_root().map(Path::to_path_buf);
        }
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        self.paint()?;
        Ok(())
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.asset_id = asset.to_string();
        self.asset_path = path.to_string();
        self.paint()
    }

    fn on_project_changed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Ok(context) = EditorContext::current() {
            self.project_root = context.project_root().map(Path::to_path_buf);
        }
        self.paint()
    }
}

impl ZoneProfileWindow {
    fn paint(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(gui) = &self.gui else {
            return Ok(());
        };
        let model = match (self.project_root.as_deref(), self.asset_path.is_empty()) {
            (Some(root), false) => {
                let source = root.join(&self.asset_path);
                ZoneProfileWindowModel::load(root, &self.asset_id, &self.asset_path, &source)
            }
            _ => ZoneProfileWindowModel {
                summary: "Open or select a Zone Profile asset to inspect overrides.".to_string(),
                ..ZoneProfileWindowModel::default()
            },
        };
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        if let Some(element) = presentation.find_element(SUMMARY_ID)? {
            presentation.set_text(element, &model.summary)?;
        }
        let block_records: Vec<UiCollectionRecord> = model
            .block_rows
            .iter()
            .map(|(type_name, detail, known)| {
                UiCollectionRecord::new(
                    UiCollectionKey::Text(type_name.clone()),
                    vec![
                        UiCollectionField::new("name", type_name.as_str()),
                        UiCollectionField::new("detail", detail.as_str()),
                        UiCollectionField::new("status", if *known { "known" } else { "unresolved" }),
                    ],
                )
            })
            .collect();
        presentation.replace_collection(BLOCKS_COLLECTION, &block_records)?;
        let diag_records: Vec<UiCollectionRecord> = model
            .diagnostics
            .iter()
            .enumerate()
            .map(|(index, msg)| {
                UiCollectionRecord::new(
                    UiCollectionKey::Integer(index as i64),
                    vec![UiCollectionField::new("message", msg.as_str())],
                )
            })
            .collect();
        presentation.replace_collection(DIAGNOSTICS_COLLECTION, &diag_records)?;
        Ok(())
    }
}
