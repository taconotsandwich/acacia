use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_audio::{
    Audio, AudioBeatEvent, AudioBusId, AudioClip, AudioClock, AudioDevices, AudioEvents, AudioInput, AudioMixer,
    AudioMixerSettings, AudioPlayOptions, BeatClock,
};
use acacia_script_rs::script::{Events, ScriptCtx, Update, script};

static BEATS: AtomicUsize = AtomicUsize::new(0);
static STARTS: AtomicUsize = AtomicUsize::new(0);
static MIXER_BUS_UPDATES: AtomicUsize = AtomicUsize::new(0);

mod script_mixer {
    use super::MIXER_BUS_UPDATES;
    use acacia_audio::script::{AudioBusId, AudioFade, AudioMixer};
    use acacia_script_rs::script::{ScriptCtx, Update, script};
    use std::sync::atomic::Ordering;

    #[script(access(resource_write(AudioMixer)))]
    #[derive(Default, Clone)]
    struct AudioMixerBusProbe {
        applied: bool,
    }

    impl Update for AudioMixerBusProbe {
        fn update(&mut self, cx: &mut ScriptCtx) {
            if self.applied {
                return;
            }
            let mut mixer = cx.resource_mut::<AudioMixer>().expect("host audio mixer");
            let music = mixer.find_bus("Music").expect("default Music bus");
            assert_eq!(music, AudioBusId::MUSIC);
            mixer
                .set_bus_volume(music, 0.25, AudioFade::IMMEDIATE)
                .expect("set bus volume");
            assert_eq!(mixer.bus_volume(music), Some(0.25));
            mixer.set_bus_muted(music, true).expect("mute bus");
            assert_eq!(mixer.bus_muted(music), Some(true));
            mixer.set_bus_soloed(music, true).expect("solo bus");
            assert_eq!(mixer.bus_soloed(music), Some(true));
            mixer.set_bus_paused(music, true).expect("pause bus");
            assert_eq!(mixer.bus_paused(music), Some(true));
            self.applied = true;
            MIXER_BUS_UPDATES.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[script(access(
    resource_write(Audio, AudioMixer, AudioInput),
    resource_read(AudioEvents, BeatClock, AudioClock, AudioMixerSettings, AudioDevices),
    event_read(AudioBeatEvent)
))]
#[derive(Default, Clone)]
struct AudioProbe {
    started: bool,
}

impl Update for AudioProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        for beat in Events::read::<AudioBeatEvent>(cx).iter() {
            if (beat.bar, beat.beat_in_bar) == (7, 2) {
                BEATS.fetch_add(1, Ordering::SeqCst);
            }
        }
        if self.started {
            return;
        }
        assert!(cx.resource::<AudioEvents>().is_some());
        assert!(cx.resource::<BeatClock>().is_some());
        assert!(cx.resource::<AudioClock>().is_some());
        assert!(cx.resource::<AudioMixerSettings>().is_some());
        assert!(cx.resource::<AudioDevices>().is_some());
        {
            let mut input = cx.resource_mut::<AudioInput>().expect("host audio input");
            input.close_all();
        }
        {
            let mut audio = cx.resource_mut::<Audio>().expect("host audio");
            let clip = AudioClip::buffered(Arc::from([0.5; 16]), 48_000, 1, 16, 0.0);
            audio
                .play(&clip, &AudioPlayOptions::default())
                .expect("script plays a clip");
        }
        {
            let mut mixer = cx.resource_mut::<AudioMixer>().expect("host audio mixer");
            let effect = mixer
                .effect_handle(AudioBusId(0), 0)
                .expect("the master bus holds its authored effect");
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
    MIXER_BUS_UPDATES.store(0, Ordering::SeqCst);
}

pub(crate) fn script_audio_mixer_bus_updates() -> usize {
    MIXER_BUS_UPDATES.load(Ordering::SeqCst)
}
