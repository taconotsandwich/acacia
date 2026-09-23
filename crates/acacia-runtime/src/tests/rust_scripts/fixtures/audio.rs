use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_audio::{
    AudioClip, AudioClock, AudioConfig, AudioDevices, AudioEvents, AudioInput, AudioMixer,
    AudioNotice, AudioState, BeatClock, BusId, DspEffectConfig, PlayOptions,
};
use acacia_script_rs::{ScriptCtx, Update, script};

static BEATS: AtomicUsize = AtomicUsize::new(0);
static STARTS: AtomicUsize = AtomicUsize::new(0);

#[script(access(
    resource_write(AudioState, AudioMixer, AudioInput),
    resource_read(AudioEvents, BeatClock, AudioClock, AudioConfig, AudioDevices),
    event_read(AudioNotice)
))]
#[derive(Default, Clone)]
struct AudioProbe {
    started: bool,
}

impl Update for AudioProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        for notice in cx.events::<AudioNotice>().iter() {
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
        assert!(cx.resource::<AudioDevices>().is_some());
        {
            let mut input = cx.resource_mut::<AudioInput>().expect("host audio input");
            assert!(!input.is_capturing());
            input.stop();
        }
        {
            let mut audio = cx.resource_mut::<AudioState>().expect("host audio state");
            let clip = AudioClip::buffered(Arc::from([0.5; 16]), 48_000, 1, 16, 0.0);
            audio
                .play(&clip, &PlayOptions::default())
                .expect("script plays a clip");
        }
        {
            let mut mixer = cx.resource_mut::<AudioMixer>().expect("host audio mixer");
            let effect = mixer
                .add_effect(BusId(0), &DspEffectConfig::Gain { gain_db: 0.0 })
                .expect("script installs an effect");
            mixer
                .set_effect_param(effect, 0, -6.0)
                .expect("script changes its parameter");
        }
        self.started = true;
        STARTS.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) fn script_audio_plugin_beats() -> usize {
    BEATS.load(Ordering::SeqCst)
}

pub(crate) fn script_audio_plugin_starts() -> usize {
    STARTS.load(Ordering::SeqCst)
}

pub(crate) fn script_audio_plugin_reset() {
    BEATS.store(0, Ordering::SeqCst);
    STARTS.store(0, Ordering::SeqCst);
}
