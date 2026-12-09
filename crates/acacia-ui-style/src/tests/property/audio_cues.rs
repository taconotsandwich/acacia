use acacia_core::AssetId;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_api::{UiEventId, UiEventPhase, UiPropertyValue, UiPropertyValueData};

use super::*;
use crate::computed::ComputedStyle;
use crate::custom::CustomProperties;
use crate::media::MediaEnvironment;
use crate::pseudo::PseudoState;
use crate::selector::DomAccess;
use crate::specified::presentation_declarations;
use crate::{CssProperty, StyleContext, StyleResolver, descriptor_by_name, parse_stylesheet};

struct SingleDom {
    tag: &'static str,
    pseudo: PseudoState,
}

impl DomAccess for SingleDom {
    fn tag(&self, _idx: u32) -> &str {
        self.tag
    }

    fn id(&self, _idx: u32) -> Option<&str> {
        None
    }

    fn classes(&self, _idx: u32) -> &[String] {
        &[]
    }

    fn pseudo_state(&self, _idx: u32) -> PseudoState {
        self.pseudo
    }

    fn parent_idx(&self, _idx: u32) -> Option<u32> {
        None
    }

    fn child_count(&self, _idx: u32) -> usize {
        0
    }

    fn child_at(&self, _idx: u32, _position: usize) -> Option<u32> {
        None
    }
}

#[test]
fn cue_grammar_parses_url_asset_none_and_optional_volume() {
    let click = descriptor_by_name("audio-cue-click").unwrap();
    assert_eq!(
        click.parse_value("url(\"sfx/click.wav\")").unwrap(),
        CssProperty::AudioCueClick(AudioCue::url("sfx/click.wav"))
    );
    assert_eq!(
        click.parse_value("\"sfx/click.wav\" 0.35").unwrap(),
        CssProperty::AudioCueClick(AudioCue::url("sfx/click.wav").with_volume(0.35))
    );
    let id = AssetId::from_stable_name("audio/click.wav");
    assert_eq!(
        click.parse_value(&format!("url(\"asset:{id}\") 1.25")).unwrap(),
        CssProperty::AudioCueClick(AudioCue::asset(id).with_volume(1.25))
    );
    assert_eq!(
        CssProperty::AudioCueClick(AudioCue::asset(id).with_volume(1.25)).format_css(),
        format!("url(\"asset:{id}\") 1.25")
    );
    assert!(click.parse_value(&format!("asset(\"{id}\")")).is_err());
    assert!(click.parse_value("url(\"asset:not-a-uuid\")").is_err());
    assert_eq!(
        click.parse_value("none").unwrap(),
        CssProperty::AudioCueClick(AudioCue::NONE)
    );
    assert!(click.parse_value("none 0.5").is_err());
    assert!(click.parse_value("url(\"sfx/click.wav\") -0.2").is_err());

    let volume = descriptor_by_name(AUDIO_CUE_VOLUME_PROPERTY).unwrap();
    assert_eq!(volume.parse_value("0").unwrap(), CssProperty::AudioCueVolume(0.0));
    assert!(volume.parse_value("-0.1").is_err());
}

#[test]
fn audio_cue_shorthands_expand_to_start_longhands() {
    let pairs = [
        ("audio-cue-hover", AudioCueSlot::HoverStart),
        ("audio-cue-press", AudioCueSlot::PressStart),
        ("audio-cue-focus", AudioCueSlot::FocusStart),
        ("audio-cue-popup", AudioCueSlot::PopupStart),
        ("audio-cue-drag", AudioCueSlot::DragStart),
        ("audio-cue-drag-over", AudioCueSlot::DragOverStart),
        ("audio-cue-mount", AudioCueSlot::MountStart),
    ];
    for (shorthand, slot) in pairs {
        let decls = presentation_declarations(shorthand, "url(\"ui.wav\") 0.8").unwrap();
        assert_eq!(decls.len(), 1, "{shorthand}");
        let mut style = ComputedStyle::default();
        let computed = decls[0]
            .value
            .compute(&CustomProperties::default(), &crate::units::Context::default())
            .unwrap()
            .value;
        crate::property::registry::apply(&mut style, &computed);
        let (event, phase) = slot.event_and_phase();
        let (source, vol) = style.audio_cues.effective_cue(event, phase).unwrap();
        assert_eq!(source, &AudioCueSource::Url("ui.wav".to_owned()));
        assert!((vol - 0.8).abs() < 1e-6);
    }
}

#[test]
fn hover_selector_resolves_cues_and_volume_inherits_from_parent() {
    let sheet = parse_stylesheet(
        r#"
        panel {
            audio-cue-volume: 0.5;
        }
        button {
            audio-cue-click: url("click.wav") 0.5;
        }
        button:hover {
            audio-cue-hover: url("hover.wav") 0.8;
            audio-cue-click: none;
        }
        "#,
    )
    .unwrap();
    let sheets = [sheet];
    let ctx = StyleContext::on(MediaEnvironment::default());
    let panel_dom = SingleDom {
        tag: "panel",
        pseudo: PseudoState::empty(),
    };
    let panel_style = StyleResolver::resolve(&panel_dom, 0, None, &sheets, ctx);
    assert!((panel_style.audio_cues.volume - 0.5).abs() < 1e-6);

    let idle_dom = SingleDom {
        tag: "button",
        pseudo: PseudoState::empty(),
    };
    let idle_style = StyleResolver::resolve(&idle_dom, 0, Some(&panel_style), &sheets, ctx);
    let (click_src, click_vol) = idle_style
        .audio_cues
        .effective_cue(UiEventId::Click, UiEventPhase::End)
        .unwrap();
    assert_eq!(click_src, &AudioCueSource::Url("click.wav".to_owned()));
    assert!((click_vol - 0.25).abs() < 1e-6);
    assert!(
        idle_style
            .audio_cues
            .get(UiEventId::Hover, UiEventPhase::Start)
            .is_none()
    );

    let hover_dom = SingleDom {
        tag: "button",
        pseudo: PseudoState::HOVER,
    };
    let hover_style = StyleResolver::resolve(&hover_dom, 0, Some(&panel_style), &sheets, ctx);
    let (hover_src, hover_vol) = hover_style
        .audio_cues
        .effective_cue(UiEventId::Hover, UiEventPhase::Start)
        .unwrap();
    assert_eq!(hover_src, &AudioCueSource::Url("hover.wav".to_owned()));
    assert!((hover_vol - 0.4).abs() < 1e-6);
    assert!(
        hover_style
            .audio_cues
            .get(UiEventId::Click, UiEventPhase::End)
            .is_none()
    );
}

#[test]
fn clearing_every_slot_returns_to_canonical_default() {
    let mut cues = AudioCues::default();
    cues.set_slot(AudioCueSlot::Click, AudioCue::url("click.wav"));
    assert_ne!(cues, AudioCues::default());
    cues.set_slot(AudioCueSlot::Click, AudioCue::NONE);
    assert_eq!(cues, AudioCues::default());
}

#[test]
fn typed_volume_rejects_negative_values() {
    let volume = descriptor_by_name(AUDIO_CUE_VOLUME_PROPERTY).unwrap();
    let bad = UiPropertyValue::new(UiPropertyValueData::Number(-0.5));
    assert!(volume.declaration_from_value(&bad, &[]).is_err());
    let good = UiPropertyValue::new(UiPropertyValueData::Number(0.75));
    assert_eq!(
        volume.declaration_from_value(&good, &[]),
        Ok(CssProperty::AudioCueVolume(0.75))
    );
}

#[test]
fn parse_attribute_supports_bare_paths_uuids_css_forms_and_optional_volume() {
    assert_eq!(AudioCue::parse_attribute("none"), Some(AudioCue::NONE));
    assert_eq!(AudioCue::parse_attribute(""), None);
    assert_eq!(AudioCue::parse_attribute("$click"), None);
    assert_eq!(
        AudioCue::parse_attribute("sfx/click.wav 0.4"),
        Some(AudioCue::url("sfx/click.wav").with_volume(0.4))
    );
    let hover_id = AssetId::from_stable_name("audio/hover.wav");
    assert_eq!(
        AudioCue::parse_attribute(&format!("{hover_id} 0.75")),
        Some(AudioCue::asset(hover_id).with_volume(0.75))
    );
    assert_eq!(
        AudioCue::parse_attribute(&format!("url(\"asset:{hover_id}\") 0.5")),
        Some(AudioCue::asset(hover_id).with_volume(0.5))
    );
    assert_eq!(
        AudioCue::parse_attribute(&format!("asset:{hover_id} 0.25")),
        Some(AudioCue::asset(hover_id).with_volume(0.25))
    );
    assert_eq!(
        AudioCue::parse_attribute("project://sfx/hover.wav 0.4"),
        Some(AudioCue::url("project://sfx/hover.wav").with_volume(0.4))
    );
    assert_eq!(AudioCue::parse_attribute("url(\"a.wav\") junk"), None);
    assert_eq!(AudioCue::parse_attribute("url(\"asset:not-a-uuid\")"), None);
    assert_eq!(AudioCue::parse_attribute("asset:not-a-uuid"), None);
    assert_eq!(AudioCue::parse_attribute("none 0.5"), None);
}
