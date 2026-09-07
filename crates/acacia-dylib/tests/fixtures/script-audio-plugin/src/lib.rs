use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use acacia_audio::{
    AudioClip, AudioClock, AudioConfig, AudioEvents, AudioMixer, AudioNotice, AudioState,
    BeatClock, BusId, DspEffectConfig, PlayOptions,
};
use acacia_dylib::export_lib;
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};

static BEATS: AtomicUsize = AtomicUsize::new(0);
static STARTS: AtomicUsize = AtomicUsize::new(0);

#[script(access(
    resource_write(AudioState, AudioMixer),
    resource_read(AudioEvents, BeatClock, AudioClock, AudioConfig),
    event_read(AudioNotice)
))]
#[derive(Default, Clone)]
struct AudioProbe {
    started: bool,
}

impl Update for AudioProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        for notice in cx.events::<AudioNotice>() {
            if let AudioNotice::Beat {
                bar: 7,
                beat_in_bar: 2,
                ..
            } = notice
            {
                BEATS.fetch_add(1, Ordering::SeqCst);
            }
        }
        if self.started {
            return;
        }
        assert!(cx.resource::<AudioEvents>().is_some());
        assert!(cx.resource::<BeatClock>().is_some());
        assert!(cx.resource::<AudioClock>().is_some());
        assert!(cx.resource::<AudioConfig>().is_some());
        {
            let audio = cx.resource_mut::<AudioState>().expect("host audio state");
            let clip = AudioClip::buffered(Arc::from([0.5; 16]), 48_000, 1, 16, 0.0);
            audio
                .play(&clip, &PlayOptions::default())
                .expect("script plays a clip");
        }
        {
            let mixer = cx.resource_mut::<AudioMixer>().expect("host audio mixer");
            mixer
                .set_effect(BusId(0), 0, Some(&DspEffectConfig::Gain { gain_db: 0.0 }))
                .expect("script installs an effect");
            mixer
                .set_effect_param(BusId(0), 0, 0, -6.0)
                .expect("script changes its parameter");
        }
        self.started = true;
        STARTS.fetch_add(1, Ordering::SeqCst);
    }
}

export_scripts!();

#[no_mangle]
pub extern "C" fn script_audio_plugin_beats() -> usize {
    BEATS.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn script_audio_plugin_starts() -> usize {
    STARTS.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn script_audio_plugin_reset() {
    BEATS.store(0, Ordering::SeqCst);
    STARTS.store(0, Ordering::SeqCst);
}

export_lib! {
    name: "script_audio_plugin",
    version: "0.1.0",
    exports: [script_audio_plugin_beats, script_audio_plugin_starts, script_audio_plugin_reset],
}
