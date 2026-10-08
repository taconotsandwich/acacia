use super::super::registry::Registry;
use super::*;
use jni::objects::{JByteArray, JClass};
use jni::{EnvUnowned, errors::ThrowRuntimeExAndDefault};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

static RECEIVERS: OnceLock<Mutex<Registry<Producer>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn receivers() -> &'static Mutex<Registry<Producer>> {
    RECEIVERS.get_or_init(Mutex::default)
}

pub(super) struct Registration(pub u64);

impl Registration {
    pub fn new(memory: &AudioMemory, producer: Producer) -> Result<Self, AudioError> {
        let id = NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                (id < i64::MAX as u64).then_some(id + 1)
            })
            .map_err(|_| error("Android MIDI receiver IDs exhausted"))?;
        receivers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(memory, id, producer)?;
        Ok(Self(id))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        receivers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(self.0);
    }
}

pub(super) extern "system" fn native_receive<'local>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    id: i64,
    bytes: JByteArray<'local>,
    offset: i32,
    count: i32,
    nanos: i64,
) {
    unowned
        .with_env(|env| -> jni::errors::Result<()> {
            let length = bytes.len(env)?;
            if offset < 0
                || count < 0
                || offset
                    .checked_add(count)
                    .is_none_or(|end| end as usize > length)
            {
                return Err(jni::errors::Error::JniCall(
                    jni::errors::JniError::InvalidArguments,
                ));
            }
            let mut receivers = receivers().lock().unwrap_or_else(PoisonError::into_inner);
            let Some(producer) = receivers.get_mut(id as u64) else {
                return Ok(());
            };
            let mut signed = [0_i8; 1024];
            let mut scratch = [0_u8; 1024];
            let mut consumed = 0;
            while consumed < count {
                let length = ((count - consumed) as usize).min(signed.len());
                bytes.get_region(env, offset + consumed, &mut signed[..length])?;
                for (to, from) in scratch.iter_mut().zip(&signed).take(length) {
                    *to = *from as u8;
                }
                producer.push(nanos.max(0) as u64 / 1000, &scratch[..length]);
                consumed += length as i32;
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}
