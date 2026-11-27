//! Fixed CPU work for the profiler's largest physical voice population.

use std::{hint::black_box, sync::Arc, time::Instant};

use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioInspection, AudioLiveCommand, AudioLiveContext, AudioLiveEdit,
    AudioLiveOutcome, AudioLiveRequest, AudioLiveResponse, AudioLiveSession, AudioMixer,
    AudioPlugin, AudioState, PlayOptions,
};
use acacia_loader::AssetLoaderPlugin;

use crate::live::views::{
    LiveSource,
    profiler::{MAX_ROWS, ProfilerText, ProfilerView},
};
use acacia_audio_session_editor::live::{
    LiveCommandId, LiveCommandState, LiveObservation, LiveStatus,
};

pub const VOICES: usize = 256;
pub const LOOKS: usize = 50;
const RATE: usize = 48_000;
const TOKEN: &str = "12345678901234567890123456789012";

pub fn empty_inspection() -> AudioInspection {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let state = app.world.remove_resource::<AudioState>().unwrap();
    let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
    AudioInspection::capture(&state, &mixer, None, None)
}

pub struct ProfilerWorkload {
    _app: App,
    state: AudioState,
    mixer: AudioMixer,
    session: AudioLiveSession,
    request: Vec<u8>,
}

impl ProfilerWorkload {
    pub fn fixture() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let mut state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        for voice in 0..VOICES {
            let hz = 200.0 + voice as f32;
            let samples: Arc<[f32]> = (0..RATE / 5)
                .map(|frame| {
                    0.001 * (2.0 * std::f32::consts::PI * hz * frame as f32 / RATE as f32).sin()
                })
                .collect();
            let frames = samples.len();
            let clip = AudioClip::buffered(
                samples,
                RATE as u32,
                1,
                frames as u64,
                frames as f64 / RATE as f64,
            );
            state
                .play(
                    &clip,
                    &PlayOptions {
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        black_box(state.render(RATE / 10).unwrap());
        state.reconcile_voices();
        state.reset_costs();
        mixer.reset_costs();
        let request = serde_json::to_vec(&AudioLiveRequest {
            id: 1,
            token: TOKEN.into(),
            command: AudioLiveCommand::Inspect,
        })
        .unwrap();
        Self {
            _app: app,
            state,
            mixer,
            session: AudioLiveSession::new(TOKEN.into()).unwrap(),
            request,
        }
    }

    /// Fifty control-thread inspections and wire serializations.
    pub fn inspect(&mut self) -> Vec<u8> {
        let mut answer = Vec::new();
        for _ in 0..LOOKS {
            let mut context = AudioLiveContext {
                audio: &mut self.state,
                mixer: &mut self.mixer,
                events: None,
                beat: None,
                input: None,
                processors: None,
                capture: None,
            };
            answer = black_box(
                self.session
                    .process(black_box(&self.request), &mut context)
                    .unwrap(),
            );
        }
        answer
    }
}

/// Fifty editor-side wire decodes of one fixed inspection.
pub fn decode(answer: &[u8]) -> AudioInspection {
    let mut response = None;
    for _ in 0..LOOKS {
        response = Some(black_box(
            serde_json::from_slice::<AudioLiveResponse>(black_box(answer)).unwrap(),
        ));
    }
    match response.unwrap().outcome {
        AudioLiveOutcome::Snapshot { snapshot } => *snapshot,
        outcome => panic!("inspection returned {outcome:?}"),
    }
}

pub fn view(snapshot: AudioInspection) -> (ProfilerView, Instant) {
    let now = Instant::now();
    let source = Frozen(Arc::new(LiveObservation {
        sequence: 1,
        runtime: 1,
        received_at: now,
        snapshot: Box::new(snapshot),
    }));
    let mut view = ProfilerView::default();
    view.update(&source);
    (view, now)
}

/// Fifty text presentations at one synthetic observation time.
pub fn draw(view: &ProfilerView, now: Instant) -> ProfilerText {
    let mut text = ProfilerText::default();
    for _ in 0..LOOKS {
        text = black_box(view.text(now));
    }
    text
}

pub fn text_bytes(text: &ProfilerText) -> usize {
    [
        &text.status,
        &text.summary,
        &text.render,
        &text.trouble,
        &text.memory,
        &text.followed,
        &text.voices,
        &text.events,
        &text.buses,
        &text.effects,
        &text.banks,
    ]
    .iter()
    .map(|part| part.len())
    .sum()
}

/// Correctness uses the benchmark's work without collecting measurements.
pub fn check() {
    let mut workload = ProfilerWorkload::fixture();
    let answer = workload.inspect();
    assert!(!answer.is_empty());
    assert!(answer.len() < 16 * 1024 * 1024, "{}", answer.len());
    let snapshot = decode(&answer);
    assert_eq!(snapshot.voices.len(), VOICES);
    let (view, now) = view(snapshot);
    let text = draw(&view, now);
    assert!(text.summary.starts_with("256 voices, 0 events, "));
    assert_eq!(text.voices.lines().count(), MAX_ROWS + 1);
    assert_eq!(text.voices.lines().last(), Some("and 224 more voices"));
    let written = text_bytes(&text);
    assert!(written > 0);
    assert!(written < 32 * 1024, "{written}");
}

struct Frozen(Arc<LiveObservation>);

impl LiveSource for Frozen {
    type CommandId = LiveCommandId;

    fn status(&self) -> Option<LiveStatus> {
        Some(LiveStatus::Connected { runtime: 1 })
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(self.0.clone())
    }

    fn send(&mut self, _: AudioLiveEdit) -> Result<LiveCommandId, String> {
        Err("the benchmark observation is read-only".into())
    }

    fn command(&self, _: LiveCommandId) -> Option<LiveCommandState> {
        None
    }
}
