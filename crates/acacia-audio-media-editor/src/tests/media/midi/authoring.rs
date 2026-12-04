//! What a document can say and how its fields read, with nothing playing.

use acacia_audio::MidiSampleLoop;
use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;

use super::super::Keyboard;
use super::super::document::MIDI_SAMPLER_DATA_TYPE;
use super::super::panel::parse_edit;
use super::{
    super::document::channels_text, super::document::definition_diagnostics, super::document::loop_text,
    super::document::new_instrument, super::document::new_region, super::document::parse_channels,
    super::document::parse_loop, super::document::parse_range, super::document::parse_samples,
    super::document::range_text, super::document::sampler_template,
};
use super::{CONTROL, NOTE_OFF, NOTE_ON, PEDAL, PROGRAM};
use acacia_audio_session_editor::document::{DocumentCheck, PanelRegistration, parse_document};
use acacia_editor_protocol::EditorRegistry;

#[test]
fn the_check_holds_a_document_to_the_runtimes_rules() {
    let good: MidiSamplerDocument = parse_document(&sampler_template("Good")).unwrap();
    let findings = definition_diagnostics(&good);
    assert!(findings.iter().all(|finding| !finding.is_error()), "{findings:?}");
    assert!(findings[0].to_string().contains("no samples"));

    let refused = |edit: fn(&mut MidiSamplerDocument), expected: &str| {
        let mut document = good.clone();
        document.samples = vec!["project://a.wav".to_owned()];
        edit(&mut document);
        let findings = definition_diagnostics(&document);
        assert!(
            findings
                .iter()
                .any(|finding| finding.is_error() && finding.to_string().contains(expected)),
            "{expected}: {findings:?}"
        );
    };
    refused(|document| document.sampler.max_voices = 0, "voices");
    refused(|document| document.sampler.looping = true, "only a MIDI file can loop");
    refused(|document| document.instruments.clear(), "instruments");
    refused(
        |document| document.instruments[0].regions[0].sample = 1,
        "unknown sample",
    );
    refused(|document| document.instruments[0].program = 128, "instruments");
    refused(
        |document| {
            let same = document.instruments[0].clone();
            document.instruments.push(same);
        },
        "instruments",
    );

    let mut looped = good.clone();
    looped.samples = vec!["project://a.wav".to_owned()];
    looped.midi_file = Some("project://a.mid".to_owned());
    looped.sampler.looping = true;
    looped.instruments[0].regions[0].sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 0,
        length_frames: 4_800,
    });
    let findings = definition_diagnostics(&looped);
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn the_template_round_trips_as_the_runtimes_own_types() {
    let text = sampler_template("Round Trip");
    assert!(text.starts_with("type = \"acacia.audio.midisampler\"\n"));
    let document: MidiSamplerDocument = parse_document(&text).unwrap();
    assert_eq!(document.name, "Round Trip");
    assert_eq!(document.bus, "Master");
    assert_eq!(document.sampler, Default::default());
    assert_eq!(document.instruments.len(), 1);
    assert_eq!(document.instruments[0].regions.len(), 1);
    assert_eq!(
        toml::to_string(&document).unwrap(),
        toml::to_string(&parse_document::<MidiSamplerDocument>(&text).unwrap()).unwrap()
    );

    // A document of nothing but its name takes every default.
    let bare: MidiSamplerDocument = parse_document("name = \"Bare\"\n").unwrap();
    assert_eq!(bare.bus, "Master");
    assert!(bare.instruments.is_empty());
}

#[test]
fn the_forms_of_a_field_read_back_what_they_show() {
    assert_eq!(channels_text(1 << 9), "10");
    assert_eq!(channels_text(parse_channels("1, 10,16").unwrap()), "1, 10, 16");
    assert_eq!(parse_channels("").unwrap(), 0);
    assert!(parse_channels("17").unwrap_err().contains("'17'"));
    assert!(parse_channels("zero").is_err());

    assert_eq!(range_text(parse_range("60-72").unwrap()), "60-72");
    assert_eq!(range_text(parse_range("60").unwrap()), "60-60");
    assert!(parse_range("72-60").is_err());
    assert!(parse_range("0-128").is_err());

    assert_eq!(loop_text(parse_loop("0, 256").unwrap()), "0, 256");
    assert_eq!(parse_loop(" ").unwrap(), None);
    assert!(parse_loop("256").is_err());

    assert_eq!(
        parse_samples("project://a.wav, ,project://b.wav"),
        ["project://a.wav", "project://b.wav"]
    );
}

#[test]
fn typing_in_a_field_edits_the_instrument_and_region_it_shows() {
    let mut document: MidiSamplerDocument = parse_document(&sampler_template("Edit")).unwrap();
    document.instruments.push(new_instrument(1));
    document.instruments[1].regions.push(new_region());
    let mut edit = |id: &str, text: &str| {
        parse_edit(id, text, 1, 1).unwrap().unwrap()(&mut document);
    };
    edit("midi-bus", "SFX");
    edit("midi-samples", "project://a.wav, project://b.wav");
    edit("midi-file", "project://a.mid");
    edit("midi-voices", "8");
    edit("midi-drum-channels", "10, 11");
    edit("midi-instrument-program", "42");
    edit("midi-release", "0.5");
    edit("midi-keys", "60-72");
    edit("midi-sample", "1");
    edit("midi-root", "64");
    edit("midi-gain", "-3");
    edit("midi-sample-loop", "0, 100");
    edit("midi-key-group", "2");
    assert_eq!(document.bus, "SFX");
    assert_eq!(document.samples.len(), 2);
    assert_eq!(document.midi_file.as_deref(), Some("project://a.mid"));
    assert_eq!(document.sampler.max_voices, 8);
    assert_eq!(document.sampler.drum_channels, (1 << 9) | (1 << 10));
    let instrument = &document.instruments[1];
    assert_eq!(instrument.program, 42);
    assert_eq!(instrument.articulation.amplitude.release_seconds, 0.5);
    assert_eq!(document.instruments[0].program, 0);
    assert_eq!(instrument.regions[0].sample, 0);
    let region = &instrument.regions[1];
    assert_eq!(range_text(region.keys), "60-72");
    assert_eq!(region.sample, 1);
    assert_eq!(region.sample_options.root_key, 64);
    assert_eq!(region.sample_options.gain_db, -3.0);
    assert_eq!(loop_text(region.sample_options.loop_region), "0, 100");
    assert_eq!(region.key_group, 2);

    assert!(parse_edit("midi-keys", "wide", 0, 0).err().unwrap().contains("'wide'"));
    assert!(parse_edit("midi-root", "many", 0, 0).err().unwrap().contains("'many'"));
    assert!(parse_edit("elsewhere", "1", 0, 0).unwrap().is_none());
    parse_edit("midi-file", "", 0, 0).unwrap().unwrap()(&mut document);
    assert_eq!(document.midi_file, None);
}

#[test]
fn the_keyboard_builds_what_its_fields_say() {
    let mut keyboard = Keyboard::default();
    assert_eq!(keyboard.note_on().unwrap(), [NOTE_ON, 60, 100]);
    assert_eq!(keyboard.note_off().unwrap(), [NOTE_OFF, 60, 0]);
    assert_eq!(keyboard.sustain(true).unwrap(), [CONTROL, PEDAL, 127]);
    assert_eq!(keyboard.sustain(false).unwrap(), [CONTROL, PEDAL, 0]);
    assert_eq!(keyboard.program_change().unwrap(), [PROGRAM, 0]);
    assert_eq!(keyboard.seconds().unwrap(), 2.0);

    keyboard.channel = "16".to_owned();
    keyboard.key = "72".to_owned();
    keyboard.velocity = "1".to_owned();
    keyboard.program = "5".to_owned();
    assert_eq!(keyboard.note_on().unwrap(), [NOTE_ON | 15, 72, 1]);
    assert_eq!(keyboard.program_change().unwrap(), [PROGRAM | 15, 5]);

    keyboard.channel = "17".to_owned();
    assert!(keyboard.note_on().unwrap_err().contains("'17'"));
    keyboard.channel = String::new();
    keyboard.key = "128".to_owned();
    assert!(keyboard.note_on().unwrap_err().contains("'128'"));
    keyboard.seconds = "-1".to_owned();
    assert!(keyboard.seconds().unwrap_err().contains("'-1'"));
}

#[test]
fn the_crate_registers_the_sampler_panel_and_its_check() {
    let mut registry = EditorRegistry::default();
    crate::register(&mut registry);

    let panels: Vec<_> = registry
        .entries::<PanelRegistration>()
        .iter()
        .map(|panel| (panel.id, panel.data_type))
        .collect();
    assert_eq!(panels, [("acacia-audio.media.midi-sampler", MIDI_SAMPLER_DATA_TYPE)]);

    let checks = registry.entries::<DocumentCheck>();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].data_type, MIDI_SAMPLER_DATA_TYPE);
    // The check registered is the sampler's: it refuses what is no sampler.
    let findings = (checks[0].check)("type = \"acacia.audio.midisampler\"\nname = 3\n");
    assert!(findings.iter().any(|finding| finding.is_error()), "{findings:?}");
}

/// The add button stages a new region on the instrument shown, unsaved.
#[test]
fn a_click_on_add_region_stages_a_region() {
    use acacia_audio_session_editor::document::DocumentSession;

    use crate::editor::{Action, Assets, Editor, act_on, panel};

    const PATH: &str = "assets/audio/piano.acaciadata";
    let assets = Assets::default().with("piano", PATH, &sampler_template("Piano"));
    let editor = Editor::over(&assets).with_panel_window();
    let regions = editor.inside(|| {
        let mut document = DocumentSession::open_asset("piano", PATH).unwrap();
        let mut panel = panel(MIDI_SAMPLER_DATA_TYPE, "acacia-audio.media.midi-sampler");
        act_on(&mut *panel, &mut document, &[Action::clicked("midi-region-add")]).unwrap();
        assert!(document.is_dirty(), "a click stages, unsaved");
        let staged: MidiSamplerDocument = document.read().unwrap();
        staged.instruments[0].regions.len()
    });
    assert_eq!(regions, 2);
}
