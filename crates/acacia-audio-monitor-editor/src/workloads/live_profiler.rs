//! Fixed CPU work for the profiler's largest physical voice population.

use acacia_audio::engine::AudioClipInternal;
use std::{hint::black_box, sync::Arc, time::Instant};

use acacia_app::App;
use acacia_audio::{
    AUDIO_INSPECTION_DOMAIN, Audio, AudioClip, AudioInspection, AudioLiveEdit, AudioMixer, AudioPlayOptions,
    AudioPlugin, decode_audio_inspection_record, engine::AudioMixerInternal as _, engine::AudioState,
};
use acacia_inspection::remote::{decode_frame, encode_frame};
use acacia_inspection::{InspectionRegistry, InspectionRequest, MAX_FRAME_BYTES, PlaySessionId, WireMessage};
use acacia_loader::AssetLoaderPlugin;

use crate::live::views::{
    LiveSource, LiveSourceError,
    profiler::{MAX_ROWS, ProfilerText, ProfilerView},
};
use acacia_audio_session_editor::live::{LiveCommandId, LiveCommandState, LiveObservation, LiveStatus};

pub const VOICES: usize = 256;
pub const LOOKS: usize = 50;
const RATE: usize = 48_000;

pub fn empty_inspection() -> AudioInspection {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let audio = app.world.remove_resource::<Audio>().unwrap();
    let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
    AudioInspection::capture(AudioState::of(&audio), &mixer, None, None)
}

pub struct ProfilerWorkload {
    app: App,
    registry: InspectionRegistry,
    session: PlaySessionId,
    request: InspectionRequest,
    frame: u64,
}

impl ProfilerWorkload {
    pub fn fixture() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        {
            let mut audio = app.world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            for voice in 0..VOICES {
                let hz = 200.0 + voice as f32;
                let samples: Arc<[f32]> = (0..RATE / 5)
                    .map(|frame| 0.001 * (2.0 * std::f32::consts::PI * hz * frame as f32 / RATE as f32).sin())
                    .collect();
                let frames = samples.len();
                let clip = AudioClip::buffered(samples, RATE as u32, 1, frames as u64, frames as f64 / RATE as f64);
                state
                    .play(
                        &clip,
                        &AudioPlayOptions {
                            looping: true,
                            ..Default::default()
                        },
                    )
                    .unwrap();
            }
            black_box(state.render(RATE / 10).unwrap());
            state.reconcile_voices();
            state.reset_costs();
        }
        app.world.resource::<AudioMixer>().reset_costs();
        let session = PlaySessionId::fresh();
        let request = InspectionRequest {
            session,
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        };
        let registry = InspectionRegistry::from_world(&app.world);
        Self {
            app,
            registry,
            session,
            request,
            frame: 0,
        }
    }

    /// Fifty control-thread inspections and wire serializations.
    pub fn inspect(&mut self) -> Vec<u8> {
        let mut answer = Vec::new();
        for _ in 0..LOOKS {
            self.frame += 1;
            let reply =
                self.registry
                    .answer_capture(Some(self.session), self.frame, self.request.clone(), &self.app.world);
            answer = black_box(encode_frame(&WireMessage::Reply { seq: self.frame, reply }).unwrap());
        }
        answer
    }
}

/// Fifty editor-side wire decodes of one fixed inspection.
pub fn decode(answer: &[u8]) -> AudioInspection {
    let mut message = None;
    for _ in 0..LOOKS {
        message = Some(black_box(decode_frame(black_box(answer), MAX_FRAME_BYTES).unwrap()));
    }
    match message.unwrap() {
        WireMessage::Reply {
            reply: Ok(snapshot), ..
        } => decode_audio_inspection_record(&snapshot.records[0]).unwrap().1,
        other => panic!("inspection returned {other:?}"),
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

    fn send(&mut self, _: AudioLiveEdit) -> Result<LiveCommandId, LiveSourceError> {
        Err(LiveSourceError::ReadOnly)
    }

    fn command(&self, _: LiveCommandId) -> Option<LiveCommandState> {
        None
    }
}
