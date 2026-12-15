use acacia_core::AssetId;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_api::{UIEventId, UIEventPhase};

use super::*;
use crate::media::MediaEnvironment;
use crate::parser::CssDropReason;
use crate::pseudo::PseudoState;
use crate::selector::DomAccess;
use crate::{
    CssProperty, StyleContext, StyleResolver, descriptor_by_name, parse_inline_style_with_diagnostics,
    parse_stylesheet, rebase_css_urls,
};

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
    let click = descriptor_by_name("-acacia-audio-cue-click").unwrap();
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
fn old_audio_cue_names_and_group_shorthands_are_unknown_properties() {
    // Unprefixed cue longhands, the removed group shorthands and their prefixed
    // spellings are not properties, so each one is refused.
    let legacy = [
        "audio-cue-hover",
        "audio-cue-press",
        "audio-cue-focus",
        "audio-cue-popup",
        "audio-cue-drag",
        "audio-cue-drag-over",
        "audio-cue-mount",
        "audio-cue-hover-start",
        "audio-cue-click",
        "audio-cue-volume",
        "-acacia-audio-cue-hover",
        "-acacia-audio-cue-press",
    ];
    for name in legacy {
        let (decls, diagnostics) = parse_inline_style_with_diagnostics(&format!("{name}: url(\"ui.wav\")"));
        assert!(decls.is_empty(), "{name} must not parse");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].reason, CssDropReason::UnknownProperty);
    }
}

#[test]
fn hover_selector_resolves_cues_and_volume_inherits_from_parent() {
    let sheet = parse_stylesheet(
        r#"
        div {
            -acacia-audio-cue-volume: 0.5;
        }
        button {
            -acacia-audio-cue-click: url("click.wav") 0.5;
        }
        button:hover {
            -acacia-audio-cue-pointerenter: url("hover.wav") 0.8;
            -acacia-audio-cue-click: none;
        }
        "#,
    )
    .unwrap();
    let sheets = [sheet];
    let ctx = StyleContext::on(MediaEnvironment::default());
    let panel_dom = SingleDom {
        tag: "div",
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
        .effective_cue(UIEventId::Click, UIEventPhase::End)
        .unwrap();
    assert_eq!(click_src, &AudioCueSource::Url("click.wav".to_owned()));
    assert!((click_vol - 0.25).abs() < 1e-6);
    assert!(
        idle_style
            .audio_cues
            .get(UIEventId::Hover, UIEventPhase::Start)
            .is_none()
    );

    let hover_dom = SingleDom {
        tag: "button",
        pseudo: PseudoState::HOVER,
    };
    let hover_style = StyleResolver::resolve(&hover_dom, 0, Some(&panel_style), &sheets, ctx);
    let (hover_src, hover_vol) = hover_style
        .audio_cues
        .effective_cue(UIEventId::Hover, UIEventPhase::Start)
        .unwrap();
    assert_eq!(hover_src, &AudioCueSource::Url("hover.wav".to_owned()));
    assert!((hover_vol - 0.4).abs() < 1e-6);
    assert!(
        hover_style
            .audio_cues
            .get(UIEventId::Click, UIEventPhase::End)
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
fn parse_css_supports_urls_assets_none_and_optional_volume() {
    assert_eq!(AudioCue::parse_css("none"), Some(AudioCue::NONE));
    assert_eq!(AudioCue::parse_css(""), None);
    let hover_id = AssetId::from_stable_name("audio/hover.wav");
    assert_eq!(
        AudioCue::parse_css(&format!("url(\"asset:{hover_id}\") 0.5")),
        Some(AudioCue::asset(hover_id).with_volume(0.5))
    );
    assert_eq!(
        AudioCue::parse_css("url(\"project://sfx/hover.wav\") 0.4"),
        Some(AudioCue::url("project://sfx/hover.wav").with_volume(0.4))
    );
    assert_eq!(AudioCue::parse_css("sfx/click.wav 0.4"), None);
    assert_eq!(AudioCue::parse_css("url(\"a.wav\") junk"), None);
    assert_eq!(AudioCue::parse_css("url(\"asset:not-a-uuid\")"), None);
    assert_eq!(AudioCue::parse_css("none 0.5"), None);

    let rebased = rebase_css_urls(
        concat!(
            r#"-acacia-audio-cue-click: url(sfx/a.wav) 0.4; "#,
            r#"-acacia-audio-cue-mount: url("sfx/b.wav"); "#,
            r#"background-image: url("asset:1234")"#,
        ),
        |url| {
            if url.contains(':') {
                url.to_owned()
            } else {
                format!("components/{url}")
            }
        },
    );
    assert_eq!(
        rebased,
        concat!(
            r#"-acacia-audio-cue-click: url("components/sfx/a.wav") 0.4; "#,
            r#"-acacia-audio-cue-mount: url("components/sfx/b.wav"); "#,
            r#"background-image: url("asset:1234")"#,
        )
    );
}

#[test]
fn effective_cue_ignores_negative_or_non_finite_inherited_volume() {
    let mut cues = AudioCues::default();
    cues.set_slot(AudioCueSlot::Click, AudioCue::url("click.wav").with_volume(0.6));

    cues.volume = -0.5;
    let (_, negative_vol) = cues.effective_cue(UIEventId::Click, UIEventPhase::End).unwrap();
    assert!((negative_vol - 0.6).abs() < 1e-6, "negative volume: {negative_vol}");

    cues.volume = f32::INFINITY;
    let (_, infinite_vol) = cues.effective_cue(UIEventId::Click, UIEventPhase::End).unwrap();
    assert!((infinite_vol - 0.6).abs() < 1e-6, "infinite volume: {infinite_vol}");
}
