use jni::Env;
use jni::objects::{JObject, JValue};

use super::java::{Resource, call};
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingCapabilities,
    input::processing::AudioInputProcessingMode as Mode,
    input::processing::AudioInputProcessingOptions as Options,
    input::processing::AudioInputProcessingState as State,
    input::processing::AudioInputProcessingStatus as Status,
};

#[derive(Clone, Copy)]
enum Kind {
    Echo,
    Noise,
    Gain,
}

impl Kind {
    fn available(self, env: &mut Env<'_>) -> Result<bool, String> {
        let class = match self {
            Self::Echo => jni::jni_str!("android/media/audiofx/AcousticEchoCanceler"),
            Self::Noise => jni::jni_str!("android/media/audiofx/NoiseSuppressor"),
            Self::Gain => jni::jni_str!("android/media/audiofx/AutomaticGainControl"),
        };
        call(env, |env| {
            env.call_static_method(
                class,
                jni::jni_str!("isAvailable"),
                jni::jni_sig!("()Z"),
                &[],
            )?
            .z()
        })
    }

    fn create<'local>(
        self,
        env: &mut Env<'local>,
        session: i32,
    ) -> Result<JObject<'local>, String> {
        call(env, |env| {
            match self {
                Self::Echo => env.call_static_method(
                    jni::jni_str!("android/media/audiofx/AcousticEchoCanceler"),
                    jni::jni_str!("create"),
                    jni::jni_sig!("(I)Landroid/media/audiofx/AcousticEchoCanceler;"),
                    &[JValue::Int(session)],
                ),
                Self::Noise => env.call_static_method(
                    jni::jni_str!("android/media/audiofx/NoiseSuppressor"),
                    jni::jni_str!("create"),
                    jni::jni_sig!("(I)Landroid/media/audiofx/NoiseSuppressor;"),
                    &[JValue::Int(session)],
                ),
                Self::Gain => env.call_static_method(
                    jni::jni_str!("android/media/audiofx/AutomaticGainControl"),
                    jni::jni_str!("create"),
                    jni::jni_sig!("(I)Landroid/media/audiofx/AutomaticGainControl;"),
                    &[JValue::Int(session)],
                ),
            }?
            .l()
        })
    }
}

pub(super) fn capabilities(env: &mut Env<'_>) -> Result<AudioInputProcessingCapabilities, String> {
    Ok(AudioInputProcessingCapabilities {
        echo_cancellation: Kind::Echo.available(env)?,
        noise_suppression: Kind::Noise.available(env)?,
        automatic_gain_control: Kind::Gain.available(env)?,
    })
}

pub(super) struct Effects([Option<Resource>; 3]);

impl Effects {
    pub(super) fn open(env: &mut Env<'_>, session: i32, options: Options) -> Self {
        let mut effects = Self([None, None, None]);
        for (index, (kind, mode)) in [
            (Kind::Echo, options.echo_cancellation),
            (Kind::Noise, options.noise_suppression),
            (Kind::Gain, options.automatic_gain_control),
        ]
        .into_iter()
        .enumerate()
        {
            let effect = (|| {
                if !kind.available(env)? {
                    return Ok(None);
                }
                let object = kind.create(env, session)?;
                if object.is_null() {
                    return Ok(None);
                }
                let resource = Resource::new(env, object)?;
                let enabled = matches!(mode, Mode::Preferred | Mode::Required);
                // A refused control change still has a readable actual state.
                // Required modes are checked against that state by the caller.
                let _ = call(env, |env| {
                    env.call_method(
                        resource.0.as_obj(),
                        jni::jni_str!("setEnabled"),
                        jni::jni_sig!("(Z)I"),
                        &[JValue::Bool(enabled)],
                    )?
                    .i()
                });
                Ok::<_, String>(Some(resource))
            })();
            effects.0[index] = effect.unwrap_or(None);
        }
        effects
    }
    test_access! {

        pub(super) fn status(&self, env: &mut Env<'_>) -> Status {
            let states = self.0.each_ref().map(|effect| {
                effect
                    .as_ref()
                    .and_then(|effect| {
                        call(env, |env| {
                            env.call_method(
                                effect.0.as_obj(),
                                jni::jni_str!("getEnabled"),
                                jni::jni_sig!("()Z"),
                                &[],
                            )?
                            .z()
                        })
                        .ok()
                    })
                    .map_or(State::Unknown, |enabled| {
                        if enabled {
                            State::Enabled
                        } else {
                            State::Disabled
                        }
                    })
            });
            Status {
                echo_cancellation: states[0],
                noise_suppression: states[1],
                automatic_gain_control: states[2],
            }
        }
    }
}
