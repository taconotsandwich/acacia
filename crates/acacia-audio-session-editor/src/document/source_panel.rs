//! The panel of last resort: a document's source text, editable. It gives
//! every typed audio document a working editor until its module mounts a
//! richer panel, and a way out when a document no longer decodes.

use acacia_audio::{AudioConversionProfile, AudioStateGroup, AudioSurfaceMaterial};
use acacia_editor_rs::UiAction;

use super::check::{Diagnostic, asset_reference_diagnostics, parse_valid};
use super::panel::{AudioPanel, PanelHost, action_text};

use crate::{audio_panel, document_check};

const SOURCE: &str = "audio-source-text";

acacia_editor_rs::package_asset!("document/source.html");

struct SourcePanel;

impl AudioPanel for SourcePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        host.set_text(SOURCE, host.document.text())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        if let Some(text) = action_text(&action)? {
            host.document.set_text(text);
        }
        Ok(())
    }
}

macro_rules! source_panel {
    ($data_type:literal) => {
        audio_panel! {
            id: concat!("acacia-audio.source.", $data_type),
            title: "Source",
            data_type: $data_type,
            document: "package://acacia-audio/document/source.html",
            landmark: SOURCE,
            order: 1000,
            actions: &[SOURCE],
            make: || Box::new(SourcePanel),
        }
    };
}

source_panel!("acacia.audio.audioevent");
source_panel!("acacia.audio.audiosnapshot");
source_panel!("acacia.audio.audiostategroup");
source_panel!("acacia.audio.audiosurfacematerial");
source_panel!("acacia.audio.audioconversionprofile");
source_panel!("acacia.audio.audiolanguagevariants");
source_panel!("acacia.audio.audioreflectsettings");

document_check!("acacia.audio.audiostategroup", check_state_group);
document_check!("acacia.audio.audiosurfacematerial", check_surface_material);
document_check!(
    "acacia.audio.audioconversionprofile",
    check_conversion_profile
);

fn check_state_group(text: &str) -> Vec<Diagnostic> {
    match parse_valid(text, AudioStateGroup::validate) {
        Ok(group) => asset_reference_diagnostics(group.asset_references()),
        Err(diagnostic) => vec![diagnostic],
    }
}

fn check_surface_material(text: &str) -> Vec<Diagnostic> {
    parse_valid(text, AudioSurfaceMaterial::validate)
        .err()
        .into_iter()
        .collect()
}

fn check_conversion_profile(text: &str) -> Vec<Diagnostic> {
    parse_valid(text, AudioConversionProfile::validate)
        .err()
        .into_iter()
        .collect()
}
