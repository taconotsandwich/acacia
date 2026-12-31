use acacia::audio::{
    Audio, AudioBankLease, AudioBankScriptExt, AudioBanks, AudioBus, AudioBusId, AudioEffectScriptExt, AudioError,
    AudioMixer, AudioMixerScriptExt, AudioVca, AudioVoice,
};
use acacia::script::{ScriptCtx, Update, script};

#[script(access(call_write(AudioBus, AudioVoice)))]
#[derive(Default, Clone)]
struct MixerControls {
    voice: Option<AudioVoice>,
}

impl Update for MixerControls {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let banks = cx.resource::<Audio>().map(|audio| {
            let banks: &AudioBanks = audio.banks();
            banks.list()
        });
        for bank in banks.unwrap_or_default() {
            let _ = bank.name(cx);
        }
        let bus = AudioMixer::get_bus_by_path(cx, "Music").unwrap_or(AudioMixer::music_bus());
        match bus.set_volume(cx, 0.5) {
            Ok(()) => {}
            Err(AudioError::InvalidBus(name)) => panic!("the mixer has no bus {name}"),
            Err(error) => panic!("{error}"),
        }
        let _ = bus.volume(cx);
        bus.set_muted(cx, true).unwrap();
        let _ = bus.muted(cx);
        bus.set_soloed(cx, true).unwrap();
        let _ = bus.soloed(cx);
        bus.set_paused(cx, true).unwrap();
        let _ = bus.paused(cx);
        let _: Option<AudioVca> = bus.vca(cx).unwrap();
        if let Ok(effect) = bus.get_effect(cx, 0) {
            effect.set_bypass(cx, true).unwrap();
        }
        if let Some(voice) = self.voice.filter(|voice| voice.is_playing(cx)) {
            voice.set_volume(cx, 0.5).unwrap();
        }
    }
}

fn main() {
    let _ = std::any::TypeId::of::<AudioMixer>();
    let _ = std::any::TypeId::of::<AudioBanks>();
    let _ = std::any::TypeId::of::<AudioBankLease>();
    let _ = (
        AudioBusId::MASTER,
        AudioBusId::MUSIC,
        AudioBusId::SFX,
        AudioBusId::VOICE,
        AudioBusId::UI,
    );
}
