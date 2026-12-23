use acacia_audio_spatial::{AudioReverbSend, AudioZoneBindings};
use acacia_ecs::World;
use acacia_zone::ZoneOverrideRegistry;
use acacia_zone::engine::install_zones;

/// Registers the audio zone override schemas under the `acacia-audio-spatial`
/// owner and keeps their typed binding in [`AudioZoneBindings`].
pub(super) struct ZoneOverrides;

impl ZoneOverrides {
    pub(super) fn register(world: &mut World) {
        install_zones(world);
        let reverb_send = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            let batch = acacia_zone::engine::begin_zone_registration(&registry, "acacia-audio-spatial")
                .expect("audio zone owner");
            let reverb_send = batch.register::<AudioReverbSend>().expect("audio zone schema");
            batch.commit().expect("audio zone schema registration");
            reverb_send
        };
        world.insert_resource(AudioZoneBindings { reverb_send });
    }
}
