//! The analysis view against a real game over a real socket, against real files,
//! and against a scripted link for the orders a game cannot be asked for on cue.

use std::time::{Duration, Instant};

use acacia_audio::{
    AudioInspection, BusAnalysisInspection, BusId, LoudnessInspection, MAX_SPECTRUM_BANDS,
    MixInspection, SpectrumInspection, SpectrumOptions, SpectrumWindow,
};

use super::*;
use crate::live::views::Refresh;
use crate::live::views::testing::{Game, RATE, Scripted, inspection, observation, sine, write_wav};
use crate::live::{LiveClient, LiveStatus};

#[path = "analysis/order.rs"]
mod order;

const MASTER: BusId = BusId(0);

fn live() -> Option<LiveStatus> {
    Some(LiveStatus::Connected { runtime: 1 })
}

/// A view reading Master from a scripted game, its starts seen through.
fn reading_master() -> (AnalysisView, Scripted, Instant) {
    let start = Instant::now();
    let mut link = Scripted {
        status: live(),
        observation: Some(observation(1, 1, inspection())),
        ..Default::default()
    };
    let mut view = AnalysisView::default();
    view.update(&mut link, start);
    view.analyze_bus(&mut link);
    link.observe_all(2);
    (view, link, start)
}

fn with_rows(rows: Vec<BusAnalysisInspection>) -> AudioInspection {
    let mut snapshot = inspection();
    snapshot.mix = Some(MixInspection {
        voices: Vec::new(),
        analysis: rows,
        hdr: Vec::new(),
    });
    snapshot
}

fn row(
    loudness: Option<LoudnessInspection>,
    spectrum: Option<SpectrumInspection>,
) -> BusAnalysisInspection {
    BusAnalysisInspection {
        bus: MASTER,
        loudness_running: true,
        spectrum_running: true,
        loudness,
        spectrum,
    }
}

fn loudness(sequence: u64, momentary: f32) -> LoudnessInspection {
    LoudnessInspection {
        momentary_lufs: Some(momentary),
        short_term_lufs: None,
        integrated_lufs: None,
        max_momentary_lufs: Some(momentary),
        max_short_term_lufs: None,
        true_peak_dbtp: None,
        loudness_range_lu: 0.0,
        percentile_10_lufs: None,
        percentile_95_lufs: None,
        sample_rate: RATE as u32,
        dsp_sample: 0,
        sequence,
    }
}

/// One band holding `level`, at a place the text gives as 1000 Hz.
fn spectrum(sequence: u64, level: f32) -> SpectrumInspection {
    let mut bands = vec![0.0; 3];
    bands[1] = level;
    SpectrumInspection {
        bands,
        first_bin: 0,
        bins_per_band: 1,
        sample_rate: RATE as u32,
        window_size: 48,
        rms: level,
        dsp_sample: 0,
        sequence,
    }
}

fn view_of(fields: SpectrumFields, clip: &str) -> AnalysisView {
    let mut view = AnalysisView::default();
    view.fields = fields;
    view.clip_field = clip.to_owned();
    view
}

/// The game's view of the tone at `level`, read from Master.
fn tone_on_master(hz: f32, level: f32, fields: SpectrumFields) -> (Game, LiveClient, AnalysisView) {
    let mut game = Game::start();
    let mut client = game.client();
    game.tone(hz, level);
    game.drive(&mut client, "a first look", |client| {
        client.observation().is_some()
    });
    let mut view = view_of(fields, "");
    view.analyze_bus(&mut client);
    (game, client, view)
}

fn until(
    game: &mut Game,
    client: &mut LiveClient,
    view: &mut AnalysisView,
    what: &str,
    done: impl Fn(&AnalysisText) -> bool,
) -> AnalysisText {
    let mut text = AnalysisText::default();
    game.drive(client, what, |client| {
        let now = Instant::now();
        view.update(client, now);
        text = view.text(now);
        done(&text)
    });
    text
}

fn rectangular() -> SpectrumFields {
    SpectrumFields {
        window: "rectangular".to_owned(),
        ..Default::default()
    }
}

/// The number after `label` in a text.
fn value_after(text: &str, label: &str) -> f32 {
    let (_, rest) = text
        .split_once(label)
        .unwrap_or_else(|| panic!("no {label} in {text}"));
    rest.split_whitespace()
        .next()
        .unwrap()
        .trim_end_matches(',')
        .parse()
        .unwrap()
}

#[test]
fn a_known_tone_on_a_bus_reads_its_frequency_and_level_in_either_unit() {
    let (mut game, mut client, mut view) = tone_on_master(1500.0, 0.5, rectangular());
    let text = until(
        &mut game,
        &mut client,
        &mut view,
        "the tone's spectrum",
        |text| text.spectrum.contains("Strongest") && text.levels.contains("Channel 2"),
    );
    assert!(text.status.contains("Live."), "{text:?}");
    assert!(text.status.contains("Reading Master."), "{text:?}");
    assert!(text.buses.contains("Master"), "{text:?}");
    // A centered mono voice reads 0.7071 of its level in each channel.
    assert!(
        text.spectrum
            .contains("Strongest 1500 Hz at -9.0 dB, RMS -12.0 dB"),
        "{text:?}"
    );
    assert!(
        text.levels
            .contains("Channel 1: peak -9.0 dB, RMS -12.0 dB"),
        "{text:?}"
    );
    assert!(
        text.levels
            .contains("Channel 2: peak -9.0 dB, RMS -12.0 dB"),
        "{text:?}"
    );
    assert!(text.graph.starts_with("M "), "{text:?}");
    assert!(text.graph.matches('L').count() > 10, "{text:?}");

    view.units = view.units.toggled();
    let text = view.text(Instant::now());
    assert!(
        text.spectrum
            .contains("Strongest 1500 Hz at 0.3536, RMS 0.2500"),
        "{text:?}"
    );
    assert!(
        text.levels.contains("Channel 1: peak 0.3536, RMS 0.2500"),
        "{text:?}"
    );
}

#[test]
fn a_known_tone_on_a_bus_reads_its_loudness_and_reset_forgets_it() {
    let (mut game, mut client, mut view) = tone_on_master(1000.0, 0.5, SpectrumFields::default());
    let text = until(
        &mut game,
        &mut client,
        &mut view,
        "the tone's loudness",
        |text| text.loudness.contains("Momentary -") && text.loudness.contains("True peak -"),
    );
    for label in ["Momentary ", "True peak "] {
        let value = value_after(&text.loudness, label);
        assert!((value + 9.03).abs() < 0.3, "{label}{value}: {text:?}");
    }

    game.silence();
    until(&mut game, &mut client, &mut view, "the quiet", |text| {
        text.levels.contains("-inf dB")
    });
    view.reset(&mut client);
    let text = until(&mut game, &mut client, &mut view, "the reset", |text| {
        text.loudness
            .contains("Momentary not measured, loudest not measured")
            && text.loudness.contains("True peak not measured")
    });
    assert!(text.status.contains("Live."), "{text:?}");

    view.stop(&mut client);
    game.drive(&mut client, "the analyzers to stop", |client| {
        client
            .observation()
            .is_some_and(|seen| seen.snapshot.mix.is_none())
    });
}

fn read_clip(view: &mut AnalysisView, project: &std::path::Path) -> AnalysisText {
    view.analyze_clip(Some(project));
    let started = Instant::now();
    loop {
        let (mut link, now) = (Scripted::default(), Instant::now());
        view.update(&mut link, now);
        let text = view.text(now);
        let settled = text.status.starts_with("Read ")
            || text.status.contains(": ") && !text.status.starts_with("Reading ");
        if settled {
            return text;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{text:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_known_tone_in_a_clip_reads_its_frequency_peak_rms_and_loudness() {
    let project = tempfile::tempdir().unwrap();
    write_wav(&project.path().join("high.wav"), &sine(1500.0, 0.5, RATE));
    write_wav(
        &project.path().join("mid.wav"),
        &sine(1000.0, 0.5, 2 * RATE),
    );
    let mut view = view_of(rectangular(), "high.wav");
    let text = read_clip(&mut view, project.path());
    assert!(text.status.contains("1.00 s of 1.00 s"), "{text:?}");
    assert_eq!(text.levels, "Peak -6.0 dB, RMS -9.0 dB", "{text:?}");
    assert!(
        text.spectrum.contains("The most each band read."),
        "{text:?}"
    );
    assert!(
        text.spectrum.contains("Strongest 1500 Hz at -6.0 dB"),
        "{text:?}"
    );

    view.units = Units::Linear;
    let text = view.text(Instant::now());
    assert_eq!(text.levels, "Peak 0.5000, RMS 0.3535", "{text:?}");
    assert!(
        text.spectrum.contains("Strongest 1500 Hz at 0.5000"),
        "{text:?}"
    );

    view.units = Units::Decibels;
    view.clip_field = "mid.wav".to_owned();
    let text = read_clip(&mut view, project.path());
    let integrated = value_after(&text.loudness, "Integrated ");
    assert!((integrated + 9.03).abs() < 0.3, "{text:?}");
    let peak = value_after(&text.loudness, "True peak ");
    assert!((peak + 6.02).abs() < 0.3, "{text:?}");
}

#[test]
fn reset_reads_a_clip_again_from_its_start() {
    let project = tempfile::tempdir().unwrap();
    write_wav(&project.path().join("tone.wav"), &sine(1500.0, 0.5, RATE));
    let mut view = view_of(SpectrumFields::default(), "tone.wav");
    let mut link = Scripted::default();
    read_clip(&mut view, project.path());
    view.reset(&mut link);
    assert!(view.text(Instant::now()).status.starts_with("Opening "));
    assert!(
        read_clip_again(&mut view)
            .status
            .contains("1.00 s of 1.00 s")
    );
}

fn read_clip_again(view: &mut AnalysisView) -> AnalysisText {
    let started = Instant::now();
    loop {
        let (mut link, now) = (Scripted::default(), Instant::now());
        view.update(&mut link, now);
        let text = view.text(now);
        if text.status.starts_with("Read ") {
            return text;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{text:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_clip_that_cannot_be_read_says_why() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("broken.wav"), b"not a wav file").unwrap();
    std::fs::write(project.path().join("notes.txt"), b"words").unwrap();
    for (name, says) in [
        ("missing.wav", "missing.wav: "),
        ("broken.wav", "broken.wav: "),
        ("notes.txt", "'.txt' is not a sound file"),
    ] {
        let mut view = view_of(SpectrumFields::default(), name);
        let text = read_clip(&mut view, project.path());
        assert!(text.status.contains(says), "{name}: {text:?}");
        assert!(text.spectrum.is_empty(), "{name}: {text:?}");
    }
    let mut view = AnalysisView::default();
    view.analyze_clip(Some(project.path()));
    assert!(
        view.text(Instant::now())
            .status
            .contains("Name a clip file")
    );
}

#[test]
fn a_bus_the_game_does_not_have_says_what_it_has() {
    let (mut view, mut link, start) =
        (AnalysisView::default(), Scripted::default(), Instant::now());
    view.analyze_bus(&mut link);
    view.update(&mut link, start);
    assert!(view.text(start).status.contains("Play the game"));

    link.status = live();
    link.observation = Some(observation(1, 1, inspection()));
    view.update(&mut link, start);
    view.bus_field = "Nope".to_owned();
    view.analyze_bus(&mut link);
    let status = view.text(start).status;
    assert!(
        status.contains("no bus 'Nope'. It has Master, Music, "),
        "{status}"
    );
    assert!(link.sent.is_empty());
}

#[test]
fn stopping_stops_what_it_costs_the_game() {
    let (mut view, mut link, start) = reading_master();
    view.stop(&mut link);
    assert_eq!(
        link.operations(),
        [
            "start_spectrum",
            "start_loudness",
            "stop_spectrum",
            "stop_loudness"
        ]
    );
    assert!(link.sent[2]["edit"]["bus"] == 0);
    assert!(view.text(start).spectrum.is_empty());

    // Reading another bus leaves no tap behind on the one read before.
    view.analyze_bus(&mut link);
    view.analyze_bus(&mut link);
    assert_eq!(
        link.operations()[4..],
        [
            "start_spectrum",
            "start_loudness",
            "stop_spectrum",
            "stop_loudness",
            "start_spectrum",
            "start_loudness"
        ]
    );
}

#[test]
fn the_boxes_set_how_it_analyzes() {
    assert_eq!(
        SpectrumFields::default().parse(),
        Ok(SpectrumOptions::default())
    );
    let fields = SpectrumFields {
        window_size: " 4096 ".to_owned(),
        window: "Blackman".to_owned(),
        hop_size: "512".to_owned(),
        min_hz: "100".to_owned(),
        max_hz: "2000.5".to_owned(),
    };
    assert_eq!(
        fields.parse(),
        Ok(SpectrumOptions {
            window_size: 4096,
            window: SpectrumWindow::Blackman,
            hop_size: 512,
            min_hz: 100.0,
            max_hz: Some(2000.5),
        })
    );

    let (mut view, mut link, start) = reading_master();
    let sent = link.sent.len();
    view.fields.hop_size = "soon".to_owned();
    view.analyze_bus(&mut link);
    let status = view.text(start).status;
    assert!(
        status.contains("Hop must be a number, not 'soon'."),
        "{status}"
    );
    assert_eq!(
        link.sent.len(),
        sent,
        "A box that does not read sends nothing"
    );

    view.fields = SpectrumFields {
        window: "triangle".to_owned(),
        ..Default::default()
    };
    view.analyze_bus(&mut link);
    assert!(view.text(start).status.contains("not 'triangle'"));
}

#[test]
fn what_the_game_refuses_says_so_and_the_rest_still_reads() {
    let fields = SpectrumFields {
        window_size: "100".to_owned(),
        ..Default::default()
    };
    let (mut game, mut client, mut view) = tone_on_master(1000.0, 0.5, fields);
    let text = until(&mut game, &mut client, &mut view, "the refusal", |text| {
        text.status.contains("The game refused") && text.loudness.contains("Momentary -")
    });
    assert!(text.status.contains("window"), "{text:?}");
    assert!(
        text.spectrum.contains("not running this spectrum"),
        "{text:?}"
    );
}

#[test]
fn the_options_reach_the_game() {
    let fields = SpectrumFields {
        window_size: "4096".to_owned(),
        window: "hamming".to_owned(),
        hop_size: "1024".to_owned(),
        min_hz: "1000".to_owned(),
        max_hz: "2000".to_owned(),
    };
    let (mut game, mut client, mut view) = tone_on_master(1500.0, 0.5, fields);
    until(
        &mut game,
        &mut client,
        &mut view,
        "the narrow spectrum",
        |text| text.spectrum.contains("Strongest 1500 Hz"),
    );
    let seen = client.observation().unwrap();
    let row = &seen.snapshot.mix.as_ref().unwrap().analysis[0];
    let spectrum = row.spectrum.as_ref().unwrap();
    assert_eq!(spectrum.window_size, 4096);
    // 11.72 Hz to the bin, from 1000 Hz to 2000 Hz.
    assert_eq!(spectrum.bins_per_band, 1);
    assert_eq!(spectrum.first_bin, 86);
    assert_eq!(spectrum.bands.len(), 85);
}

/// The most a reading can hold.
fn longest_reading() -> SpectrumInspection {
    SpectrumInspection {
        bands: (0..MAX_SPECTRUM_BANDS)
            .map(|band| (band % 7) as f32 / 7.0 + 0.01)
            .collect(),
        first_bin: 0,
        bins_per_band: 16,
        sample_rate: RATE as u32,
        window_size: 16_384,
        rms: 0.5,
        dsp_sample: 0,
        sequence: 1,
    }
}

#[test]
fn a_view_draws_at_its_rate_however_fast_frames_come() {
    let start = Instant::now();
    let mut refresh = Refresh::default();
    let draws = (0..10_000u64)
        .filter(|frame| refresh.due(start + Duration::from_millis(*frame)))
        .count();
    assert_eq!(draws, 100);

    let mut refresh = Refresh::default();
    assert!(refresh.due(start));
    assert!(!refresh.due(start));
    refresh.hurry();
    assert!(refresh.due(start), "What the user did shows at once");
}

#[test]
fn what_a_view_writes_is_bounded_and_only_what_changed() {
    let reading = longest_reading();
    let text = show::spectrum_text(&reading, Units::Decibels);
    assert!(text.lines().count() <= MAX_ROWS + 1, "{text}");
    assert!(text.len() < 1024, "{}", text.len());
    let path = show::graph_path(&reading);
    assert!(path.matches(['M', 'L']).count() <= GRAPH_COLUMNS, "{path}");
    assert!(path.len() < 32 * GRAPH_COLUMNS, "{}", path.len());

    let mut shown = crate::live::views::Shown::default();
    assert!(shown.changed("graph", &path));
    assert!(!shown.changed("graph", &path));
    assert!(shown.changed("graph", "M 0 0"));
    assert_eq!(shown.writes(), 2);
}

#[test]
fn a_draw_of_the_longest_reading_takes_a_small_part_of_its_time() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(1, -20.0)), Some(longest_reading()))]),
    ));
    view.update(&mut link, start);
    const DRAWS: u32 = 1000;
    let timing = Instant::now();
    for _ in 0..DRAWS {
        std::hint::black_box(view.text(start));
    }
    let each = timing.elapsed() / DRAWS;
    // Against 100 ms between draws: a coarse bound, for a loaded machine.
    assert!(each < Duration::from_millis(5), "A draw took {each:?}");
}

#[test]
fn units_say_what_they_are() {
    assert_eq!(Units::Decibels.level(0.0), "-inf dB");
    assert_eq!(Units::Decibels.level(1.0), "0.0 dB");
    assert_eq!(Units::Decibels.level(0.5), "-6.0 dB");
    assert_eq!(Units::Linear.level(0.5), "0.5000");
    assert_eq!(Units::default().toggled(), Units::Linear);
    assert_eq!(Units::Linear.toggled(), Units::Decibels);
}

#[test]
fn an_empty_graph_lies_along_the_foot() {
    assert_eq!(
        show::graph_path(&SpectrumInspection::default()),
        format!("M 0 {0:.1} L {1:.1} {0:.1}", GRAPH_SIZE[1], GRAPH_SIZE[0])
    );
}

#[test]
fn the_graph_finds_a_tone_where_the_scale_puts_it() {
    // Bands at 0, 1000 and 2000 Hz, on a scale from 20 Hz to 2000 Hz: the tone at
    // the top of the graph, the others at its foot.
    let path = show::graph_path(&spectrum(1, 1.0));
    let x = GRAPH_SIZE[0] * (1000.0_f32 / 20.0).ln() / (2000.0_f32 / 20.0).ln();
    assert_eq!(
        path,
        format!(
            "M 0.0 {foot:.1} L {x:.1} 0.0 L {right:.1} {foot:.1}",
            foot = GRAPH_SIZE[1],
            right = GRAPH_SIZE[0]
        )
    );
}
