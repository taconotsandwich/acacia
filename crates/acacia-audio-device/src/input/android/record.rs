use acacia_audio_mixer::input::processing::AudioInputProcessingVerificationInternal;
use jni::Env;
use jni::objects::{JObject, JValue};

use super::device;
use super::effects::Effects;
use super::java::{Resource, call};
use crate::input::DeviceFormat;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingMode as Mode,
    input::processing::AudioInputProcessingStatus, input::types::AudioInputOptions,
};

const PCM_FLOAT: i32 = 4;

pub(super) struct Record {
    // Processing resources must release before their AudioRecord session.
    effects: Effects,
    resource: Resource,
    pub(super) rate: u32,
    pub(super) channels: u16,
    pub(super) chunk: usize,
}

impl Record {
    pub(super) fn open(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
        options: &AudioInputOptions,
        rate: u32,
        exact: bool,
    ) -> Result<Self, String> {
        call(env, |env| {
            env.with_local_frame(32, |env| {
                Ok(Self::open_inner(env, activity, options, rate, exact))
            })
        })?
    }

    fn open_inner(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
        options: &AudioInputOptions,
        rate: u32,
        exact: bool,
    ) -> Result<Self, String> {
        if options.source_channel.is_some_and(|channel| channel >= 2) {
            return Err("Android capture supports selecting channel 0 or 1".into());
        }
        let preferred_channels = if options.channels >= 2 || options.source_channel == Some(1) {
            2
        } else {
            1
        };
        let chunk = if options.buffer_size == 0 {
            256
        } else {
            options.buffer_size as usize
        };
        if chunk > 1_048_576 {
            return Err("Android input buffer_size must be at most 1048576 frames".into());
        }
        let requested_rate =
            i32::try_from(rate).map_err(|_| "input sample rate exceeds Android's range")?;
        let mut selected = None;
        'format: for channels in (1..=preferred_channels).rev() {
            if options
                .source_channel
                .is_some_and(|channel| channel >= channels)
            {
                continue;
            }
            if exact && channels != preferred_channels {
                continue;
            }
            let mask = if channels == 1 { 16 } else { 12 };
            for candidate in [requested_rate, 48_000, 44_100, 16_000] {
                if exact && candidate != requested_rate {
                    continue;
                }
                let size = call(env, |env| {
                    env.call_static_method(
                        jni::jni_str!("android/media/AudioRecord"),
                        jni::jni_str!("getMinBufferSize"),
                        jni::jni_sig!("(III)I"),
                        &[
                            JValue::Int(candidate),
                            JValue::Int(mask),
                            JValue::Int(PCM_FLOAT),
                        ],
                    )?
                    .i()
                })?;
                if size > 0 {
                    selected = Some((channels, mask, candidate, size));
                    break 'format;
                }
            }
        }
        let (channels, mask, rate, minimum) =
            selected.ok_or("Android input has no supported float format")?;
        let buffer_bytes = minimum.max((chunk * usize::from(channels) * 8) as i32);
        let processed = [
            options.processing.echo_cancellation,
            options.processing.noise_suppression,
            options.processing.automatic_gain_control,
        ]
        .into_iter()
        .any(|mode| matches!(mode, Mode::Preferred | Mode::Required));
        // VoiceRecognition avoids the communication preset's automatic
        // processing; controls below still report what the device enabled.
        let source = if processed { 7 } else { 6 };
        let object = call(env, |env| {
            env.new_object(
                jni::jni_str!("android/media/AudioRecord"),
                jni::jni_sig!("(IIIII)V"),
                &[
                    JValue::Int(source),
                    JValue::Int(rate),
                    JValue::Int(mask),
                    JValue::Int(PCM_FLOAT),
                    JValue::Int(buffer_bytes),
                ],
            )
        })?;
        let resource = Resource::new(env, object)?;
        let state = call(env, |env| {
            env.call_method(
                resource.0.as_obj(),
                jni::jni_str!("getState"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()
        })?;
        if state != 1 {
            return Err("Android input could not initialize AudioRecord".into());
        }
        device::select(
            env,
            activity,
            resource.0.as_obj(),
            options.device.as_deref(),
        )?;
        let session = call(env, |env| {
            env.call_method(
                resource.0.as_obj(),
                jni::jni_str!("getAudioSessionId"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()
        })?;
        let effects = Effects::open(env, session, options.processing);
        options
            .processing
            .verify(effects.status(env))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            effects,
            resource,
            rate: rate as u32,
            channels,
            chunk,
        })
    }
    test_access! {

        pub(super) fn start(&self, env: &mut Env<'_>) -> Result<(), String> {
            call(env, |env| {
                env.call_method(
                    self.object(),
                    jni::jni_str!("startRecording"),
                    jni::jni_sig!("()V"),
                    &[],
                )
                .map(|_| ())
            })?;
            let recording = call(env, |env| {
                env.call_method(
                    self.object(),
                    jni::jni_str!("getRecordingState"),
                    jni::jni_sig!("()I"),
                    &[],
                )?
                .i()
            })?;
            if recording != 3 {
                return Err("Android input did not start recording".into());
            }
            Ok(())
        }
    }

    pub(super) fn stop(&self, env: &mut Env<'_>) -> Result<(), String> {
        call(env, |env| {
            env.call_method(
                self.object(),
                jni::jni_str!("stop"),
                jni::jni_sig!("()V"),
                &[],
            )
            .map(|_| ())
        })
    }
    test_access! {

        pub(super) fn status(&self, env: &mut Env<'_>) -> AudioInputProcessingStatus {
            self.effects.status(env)
        }
    }

    pub(super) fn format(
        &self,
        env: &mut Env<'_>,
        requested: Option<&str>,
    ) -> Result<DeviceFormat, String> {
        let identity = device::identity(env, self.object())?;
        let id = identity.as_ref().map_or(-1, |(id, _)| *id);
        let format = DeviceFormat {
            buffering: Default::default(),
            id: cpal::DeviceId::new(cpal::HostId::AAudio, id.to_string()).to_string(),
            name: identity.map_or_else(|| "Default Android input".into(), |(_, name)| name),
            channels: self.channels,
            sample_rate: self.rate,
        };
        if let Some(requested) = requested
            && requested != "aaudio:-1"
            && requested != format.id
        {
            return Err(format!("Android did not route capture to {requested:?}"));
        }
        Ok(format)
    }

    pub(super) fn object(&self) -> &JObject<'_> {
        self.resource.0.as_obj()
    }
}
