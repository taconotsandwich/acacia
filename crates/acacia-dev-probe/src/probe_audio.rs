pub(super) fn probe() -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no default audio output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let errors = sender.clone();
    // Exercise the host callback without starting the engine mixer or DSP clock.
    let stream = device
        .build_output_stream_raw(
            config.into(),
            format,
            move |data, _| {
                let _ = sender.try_send(Ok(()));
                silence(data);
            },
            move |error| {
                let _ = errors.try_send(Err(error.to_string()));
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(std::time::Duration::from_millis(750))
        .map_err(|e| format!("default audio output callback: {e}"))?
}

fn silence(data: &mut cpal::Data) {
    use cpal::SampleFormat;
    macro_rules! fill {
        ($sample:ty) => {
            data.as_slice_mut::<$sample>()
                .expect("CPAL sample format")
                .fill(<$sample as cpal::Sample>::EQUILIBRIUM)
        };
    }
    match data.sample_format() {
        SampleFormat::I8 => fill!(i8),
        SampleFormat::I16 => fill!(i16),
        SampleFormat::I24 => fill!(cpal::I24),
        SampleFormat::I32 => fill!(i32),
        SampleFormat::I64 => fill!(i64),
        SampleFormat::U8 => fill!(u8),
        SampleFormat::U16 => fill!(u16),
        SampleFormat::U24 => fill!(cpal::U24),
        SampleFormat::U32 => fill!(u32),
        SampleFormat::U64 => fill!(u64),
        SampleFormat::F32 => fill!(f32),
        SampleFormat::F64 => fill!(f64),
        SampleFormat::DsdU8 | SampleFormat::DsdU16 | SampleFormat::DsdU32 => {
            data.bytes_mut().fill(0x69)
        }
        _ => data.bytes_mut().fill(0),
    }
}
