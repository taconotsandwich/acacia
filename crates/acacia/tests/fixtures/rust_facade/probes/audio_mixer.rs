use acacia::audio::{Audio, AudioBankLease, AudioBanks, AudioBusId, AudioError, AudioFade, AudioMixer};
use acacia::script::{ScriptCtx, Update, script};

#[script(access(resource_write(AudioMixer), resource_read(Audio)))]
#[derive(Default, Clone)]
struct MixerControls;

impl Update for MixerControls {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(audio) = cx.resource::<Audio>() {
            let banks: &AudioBanks = audio.banks();
            let _ = banks.list();
        }
        let mut mixer = cx.resource_mut::<AudioMixer>().expect("host audio mixer");
        let bus = mixer.find_bus("Music").unwrap_or(AudioBusId::MUSIC);
        match mixer.set_bus_volume(bus, 0.5, AudioFade::IMMEDIATE) {
            Ok(()) => {}
            Err(AudioError::InvalidBus(name)) => panic!("the mixer has no bus {name}"),
            Err(error) => panic!("{error}"),
        }
        let _ = mixer.bus_volume(bus);
        mixer.set_bus_muted(bus, true).unwrap();
        let _ = mixer.bus_muted(bus);
        mixer.set_bus_soloed(bus, true).unwrap();
        let _ = mixer.bus_soloed(bus);
        mixer.set_bus_paused(bus, true).unwrap();
        let _ = mixer.bus_paused(bus);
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
