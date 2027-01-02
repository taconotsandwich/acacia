use acacia_audio::engine::AudioClipInternal;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_audio::{
    Audio, AudioBeatEvent, AudioClip, AudioClock, AudioDevices, AudioEffectScriptExt, AudioEvents, AudioInput,
    AudioMixer, AudioMixerScriptExt, AudioMixerSettings, AudioPlayOptions, BeatClock,
};
use acacia_script_rs::script::{Events, ScriptCtx, Update, script};

static BEATS: AtomicUsize = AtomicUsize::new(0);
static STARTS: AtomicUsize = AtomicUsize::new(0);
static MIXER_BUS_UPDATES: AtomicUsize = AtomicUsize::new(0);

mod script_mixer {
    use super::MIXER_BUS_UPDATES;
    use acacia_audio::script::{AudioBus, AudioMixer, AudioMixerScriptExt};
    use acacia_script_rs::script::{ScriptCtx, Update, script};
    use std::sync::atomic::Ordering;

    #[script(access(call_write(AudioBus)))]
    #[derive(Default, Clone)]
    struct AudioMixerBusProbe {
        applied: bool,
    }

    impl Update for AudioMixerBusProbe {
        fn update(&mut self, cx: &mut ScriptCtx) {
            if self.applied {
                return;
            }
            let music = AudioMixer::get_bus_by_path(cx, "Music").expect("default Music bus");
            assert_eq!(music, AudioMixer::music_bus());
            music.set_volume(cx, 0.25).expect("set bus volume");
            assert_eq!(music.volume(cx).expect("bus volume"), 0.25);
            music.set_muted(cx, true).expect("mute bus");
            assert!(music.muted(cx).expect("bus mute"));
            music.set_soloed(cx, true).expect("solo bus");
            assert!(music.soloed(cx).expect("bus solo"));
            music.set_paused(cx, true).expect("pause bus");
            assert!(music.paused(cx).expect("bus pause"));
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
            let voice = {
                let mut audio = cx.resource_mut::<Audio>().expect("host audio");
                let clip = AudioClip::buffered(Arc::from([0.5; 16]), 48_000, 1, 16, 0.0);
                audio
                    .play(&clip, &AudioPlayOptions::default())
                    .expect("script plays a clip")
            };
            voice.set_volume(cx, 0.5).expect("script changes its voice");
            assert_eq!(voice.volume(cx).expect("voice volume"), 0.5);
            voice.set_volume(cx, 1.0).expect("script restores its voice");
        }
        AudioMixer::master_bus()
            .get_effect(cx, 0)
            .expect("the master bus holds its authored effect")
            .set_parameter(cx, 0, -6.0)
            .expect("script changes its parameter");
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
