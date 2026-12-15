//! The surface material document's panel: its values, the node that takes it,
//! and the materials the open world names that no asset answers.

use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use serde::{Deserialize, Serialize};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, DocumentSource, PanelHost, action_text, asset_reference_diagnostics,
};

use super::{
    room::ROOM,
    scene::{self, Attached, WorldNode},
};

const MATERIAL_DATA_TYPE: &str = "acacia.audio.audiosurfacematerial";

const SURFACE: &str = "acacia.audio.AudioSurface";
/// The field of each component that names a material.
const MATERIAL_FIELDS: [(&str, &str); 2] = [(ROOM, "WallMaterial"), (SURFACE, "Material")];

const NAME: &str = "material-name";
const OCCLUSION: &str = "material-occlusion";
const OBSTRUCTION: &str = "material-obstruction";
const ABSORPTION_LOW: &str = "material-absorption-low";
const ABSORPTION_MID: &str = "material-absorption-mid";
const ABSORPTION_HIGH: &str = "material-absorption-high";
const ASSIGN: &str = "material-assign";
const CHECK: &str = "material-check";
const MISSING: &str = "material-missing";
const NUMBERS: [&str; 5] = [OCCLUSION, OBSTRUCTION, ABSORPTION_LOW, ABSORPTION_MID, ABSORPTION_HIGH];

acacia_editor_rs::package_asset!("spatial/material.html");

/// The text of a new material named `name`, which stops and absorbs nothing
/// until it is authored.
pub(super) fn material_template(name: &str) -> String {
    format!("type = \"{MATERIAL_DATA_TYPE}\"\nname = \"{name}\"\n")
}

// After the source: `src/tests/document.rs` holds that this type opens on it.
audio_panel! {
    id: "acacia-audio.spatial.material",
    title: "Material",
    data_type: MATERIAL_DATA_TYPE,
    document: "package://acacia-audio/spatial/material.html",
    landmark: NAME,
    order: 900,
    actions: &[
        NAME,
        OCCLUSION,
        OBSTRUCTION,
        ABSORPTION_LOW,
        ABSORPTION_MID,
        ABSORPTION_HIGH,
        ASSIGN,
        CHECK,
    ],
    make: || Box::new(MaterialPanel),
}

/// The document as it is authored. An `AudioSurfaceMaterial` holds `f32`s, and
/// those widen on their way into the file: a typed 0.1 would stay 0.1 here and
/// read 0.10000000149011612 there. What the importer takes is still the
/// source panel's check of the real type.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Authored {
    pub(super) name: String,
    #[serde(default)]
    pub(super) transmission: Transmission,
    #[serde(default)]
    pub(super) absorption: [f64; 3],
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Transmission {
    pub(super) occlusion: f64,
    pub(super) obstruction: f64,
}

impl Authored {
    /// The number the field `id` edits.
    pub(super) fn number(&mut self, id: &str) -> Option<&mut f64> {
        Some(match id {
            OCCLUSION => &mut self.transmission.occlusion,
            OBSTRUCTION => &mut self.transmission.obstruction,
            ABSORPTION_LOW => &mut self.absorption[0],
            ABSORPTION_MID => &mut self.absorption[1],
            ABSORPTION_HIGH => &mut self.absorption[2],
            _ => return None,
        })
    }
}

struct MaterialPanel;

use acacia_audio_session_editor::document::PanelError;

impl AudioPanel for MaterialPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let mut material: Authored = host.document.read()?;
        host.set_text(NAME, &material.name)?;
        for id in NUMBERS {
            let number = material.number(id).map_or(0.0, |number| *number);
            host.set_text(id, &number.to_string())?;
        }
        show_missing(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?
            .to_string();
        if let Some(text) = action_text(&action)? {
            return edit(host, &id, text);
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        match id.as_str() {
            ASSIGN => assign(host),
            CHECK => show_missing(host),
            _ => Ok(()),
        }
    }
}

fn edit(host: &mut PanelHost<'_>, id: &str, text: String) -> Result<(), PanelError> {
    if id == NAME {
        return Ok(host.document.stage(|material: &mut Authored| material.name = text)?);
    }
    let Ok(value) = text.parse::<f64>() else {
        host.document.report(Diagnostic::error(
            None,
            format!("'{text}' is not a number from 0 to 1."),
        ));
        return Ok(());
    };
    host.document.stage(|material: &mut Authored| {
        if let Some(number) = material.number(id) {
            *number = value;
        }
    })?;
    Ok(())
}

/// The field of `attached` this material goes in: a room's walls, or a
/// collider's surface.
pub(super) fn material_field(attached: &[Attached]) -> Option<(&'static str, &'static str)> {
    attached.iter().find_map(|attached| {
        MATERIAL_FIELDS
            .into_iter()
            .find(|(component, _)| *component == attached.component)
    })
}

fn assign(host: &mut PanelHost<'_>) -> Result<(), PanelError> {
    let DocumentSource::Asset { path, .. } = host.document.source() else {
        return Ok(());
    };
    let reference = format!("project://{path}");
    let target = match scene::active().map_err(PanelError::Ui)? {
        Some(node) => material_field(&scene::inspected(&node).map_err(PanelError::Ui)?).map(|field| (node, field)),
        None => None,
    };
    let Some((node, (component, field))) = target else {
        host.document.report(Diagnostic::error(
            None,
            "Select a node with an AudioSurface or an AudioRoom to assign this material to.",
        ));
        return Ok(());
    };
    scene::set_text(&node, component, field, &reference).map_err(PanelError::Ui)?;
    show_missing(host)
}

/// Each material a node of `nodes` names, with the node's name.
pub(super) fn named_materials(nodes: &[WorldNode]) -> Vec<(&str, &str)> {
    let mut named = Vec::new();
    for node in nodes {
        for attached in &node.attached {
            for (component, field) in MATERIAL_FIELDS {
                let reference = attached.fields.text(field);
                if attached.component == component && !reference.is_empty() {
                    named.push((node.name.as_str(), reference));
                }
            }
        }
    }
    named
}

fn show_missing(host: &mut PanelHost<'_>) -> Result<(), PanelError> {
    let nodes = scene::world().map_err(PanelError::Ui)?;
    let lines: Vec<String> = named_materials(&nodes)
        .into_iter()
        .flat_map(|(node, reference)| {
            asset_reference_diagnostics([reference])
                .into_iter()
                .map(move |diagnostic| format!("{node}: {}", diagnostic.message))
        })
        .collect();
    host.set_text(MISSING, &lines.join("\n"))
}
