use acacia_audio_spatial::{AudioReverbSend, AudioZoneBindings};
use acacia_ecs::World;
use acacia_zone::ZoneOverrideRegistry;
use acacia_zone::engine::Zones;

/// Registers the audio zone override schemas under the `acacia-audio-spatial`
/// owner and keeps their typed binding in [`AudioZoneBindings`].
pub(super) struct ZoneOverrides;

impl ZoneOverrides {
    pub(super) fn register(world: &mut World) {
        Zones::install(world);
        let reverb_send = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            let batch = registry
                .begin_registration("acacia-audio-spatial")
                .expect("audio zone owner");
            let reverb_send = batch.register::<AudioReverbSend>().expect("audio zone schema");
            batch.commit().expect("audio zone schema registration");
            reverb_send
        };
        world.insert_resource(AudioZoneBindings { reverb_send });
    }
}
