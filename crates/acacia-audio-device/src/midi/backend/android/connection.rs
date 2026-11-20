use super::*;
use jni::objects::{Global, JObject};
use jni::{Env, JavaVM, NativeMethod};

pub(super) struct Connection {
    receiver: Option<receiver::Registration>,
    object: Global<JObject<'static>>,
    vm: JavaVM,
    pub(super) storage: acacia_audio_core::memory::MemoryReservation,
}

impl Connection {
    pub fn open(
        memory: &AudioMemory,
        device: i32,
        port: i32,
        receiver: Option<receiver::Registration>,
    ) -> Result<Self, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, 0)?;
        let id = receiver.as_ref().map_or(0, |value| value.0);
        let (object, vm) = with_activity(|env, activity| {
            Ok(call(env, |env| {
                let vm = env.get_java_vm()?;
                let class = load_class(env, activity, CLASS)?;
                // SAFETY: native_receive is the static JNI (J[BIIJ)V callback.
                unsafe {
                    env.register_native_methods(
                        &class,
                        &[NativeMethod::from_raw_parts(
                            jni::jni_str!("nativeReceive"),
                            jni::jni_str!("(J[BIIJ)V"),
                            receiver::native_receive as *mut std::ffi::c_void,
                        )],
                    )?;
                }
                let object = env
                    .call_static_method(
                        class,
                        jni::jni_str!("open"),
                        jni::jni_sig!(
                            "(Landroid/content/Context;IIZJ)Lcom/acacia/audio/MidiConnection;"
                        ),
                        &[
                            activity.into(),
                            JValue::Int(device),
                            JValue::Int(port),
                            JValue::Bool(receiver.is_some()),
                            JValue::Long(id as i64),
                        ],
                    )?
                    .l()?;
                match env.new_global_ref(&object) {
                    Ok(object) => Ok((object, vm)),
                    Err(error) => {
                        env.exception_clear();
                        let _ = env.call_method(
                            object,
                            jni::jni_str!("close"),
                            jni::jni_sig!("()V"),
                            &[],
                        );
                        env.exception_clear();
                        Err(error)
                    }
                }
            }))
        })
        .and_then(std::convert::identity)
        .map_err(error)?;
        Ok(Self {
            receiver,
            object,
            vm,
            storage,
        })
    }

    fn invoke<T>(
        &self,
        operation: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
    ) -> Result<T, AudioError> {
        self.vm
            .attach_current_thread(|env| {
                Ok::<_, jni::errors::Error>(call(env, |env| operation(env, self.object.as_obj())))
            })
            .map_err(error)?
            .map_err(error)
    }

    pub fn ready(&self) -> Result<bool, AudioError> {
        self.invoke(|env, object| {
            env.call_method(object, jni::jni_str!("ready"), jni::jni_sig!("()Z"), &[])?
                .z()
        })
    }

    pub fn send(&self, bytes: &[u8]) -> Result<(), AudioError> {
        let _transfer = self.storage.reserve_additional(bytes.len() as u64)?;
        self.invoke(|env, object| {
            let bytes = env.byte_array_from_slice(bytes)?;
            env.call_method(
                object,
                jni::jni_str!("send"),
                jni::jni_sig!("([B)V"),
                &[(&bytes).into()],
            )
            .map(|_| ())
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Retire native callback ownership before Java close; callbacks already
        // queued by Android cannot reach a recycled receiver ID or freed ring.
        self.receiver.take();
        if let Err(error) = self.invoke(|env, object| {
            env.call_method(object, jni::jni_str!("close"), jni::jni_sig!("()V"), &[])
                .map(|_| ())
        }) {
            eprintln!("Android MIDI close failed: {error}");
        }
    }
}
