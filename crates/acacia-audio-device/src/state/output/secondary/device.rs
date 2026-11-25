//! A second native stream, kept on a thread of its own the way the main one
//! is. Nothing here reaches `ACTIVE_OUTPUT` or the main consumer.

use acacia_audio_mixer::backend::AudioBackendInternal;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, StreamTrait};

use super::renderer::{SecondaryRenderer, SecondaryShared};
use acacia_audio_core::{AudioMemory, SpeakerLayout};
use acacia_audio_io::output::{AudioOutputFormat, ThreadOwner};
use acacia_audio_mixer::schema::output::SecondaryOutputConfig;

pub(super) fn open(
    config: &SecondaryOutputConfig,
    mut renderer: SecondaryRenderer,
    shared: &Arc<SecondaryShared>,
    layout: SpeakerLayout,
    memory: AudioMemory,
) -> Result<(ThreadOwner, AudioOutputFormat), String> {
    let device = config.device.clone();
    let backend = config.backend;
    let shared = Arc::clone(shared);
    let (owner, format, _requests) = ThreadOwner::spawn_event_service(
        "audio-secondary-output",
        move || {
            let host = acacia_audio_mixer::backend::host_for(backend, device.as_deref())?;
            let device = acacia_audio_io::devices::find_native_device(
                &host,
                acacia_audio_io::AudioDeviceKind::Output,
                device.as_deref(),
            )?;
            let default = device
                .default_output_config()
                .map_err(|error| format!("failed to get default output config: {error}"))?;
            let supported = device
                .supported_output_configs()
                .map(|configs| configs.collect::<Vec<_>>())
                .unwrap_or_default();
            let sample_rate = renderer.sample_rate();
            let channels = layout.channels() as u16;
            let selected = acacia_audio_io::device_config::config_at_rate(
                sample_rate,
                channels,
                default,
                &supported,
            )
            .ok_or_else(|| {
                format!("device has no PCM configuration at the {sample_rate} Hz mix rate")
            })?;
            renderer
                .convert_to(&layout, selected.channels(), &memory)
                .map_err(|error| error.to_string())?;
            let mut pcm = acacia_audio_io::device_pcm::DevicePcm::new(
                selected.channels(),
                selected.sample_format(),
                Some(&memory),
            )
            .map_err(|error| error.to_string())?;
            let stream = device
                .build_output_stream_raw(
                    selected.config(),
                    selected.sample_format(),
                    move |data: &mut cpal::Data, _: &cpal::OutputCallbackInfo| {
                        pcm.output(data, |output| renderer.render(output));
                    },
                    move |error: cpal::Error| stream_error(&shared, &error),
                    acacia_audio_mixer::backend::stream_creation_timeout(&device),
                )
                .map_err(|error| format!("failed to build output stream: {error}"))?;
            stream
                .play()
                .map_err(|error| format!("failed to play output stream: {error}"))?;
            let format = AudioOutputFormat {
                buffering: Default::default(),
                backend: acacia_audio_mixer::backend::AudioBackend::from_host(host.id())
                    .map_err(|error| error.to_string())?,
                device_id: device.id().map(|id| id.to_string()).unwrap_or_default(),
                device_name: device.description().map_or_else(
                    |_| device.to_string(),
                    |description| description.name().to_owned(),
                ),
                sample_rate: selected.sample_rate(),
                channels: selected.channels(),
            };
            Ok((stream, format, crossbeam_channel::never::<()>()))
        },
        |_: &mut cpal::Stream, (): ()| {},
        |_, _: Option<()>| None,
        std::convert::identity::<String>,
    )?;
    Ok((owner, format))
}
test_access! {

/// The same split the main stream makes: an xrun or a route change does not
/// end a stream, and anything else needs a new one. A secondary stops here.
pub(super) fn stream_error(shared: &SecondaryShared, error: &cpal::Error) {
    if acacia_audio_io::output::requires_rebuild(error.kind()) {
        shared.report_lost(error.to_string());
    }
}
}
