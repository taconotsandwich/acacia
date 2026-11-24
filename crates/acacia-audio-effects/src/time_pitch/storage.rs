use acacia_audio_core::AudioError;

pub(super) fn vocoder_bytes(window: usize) -> Result<usize, AudioError> {
    let invalid = || AudioError::InvalidParameter {
        name: "vocoder storage",
        reason: "capacity exceeds the addressable range",
    };
    let plans = acacia_audio_core::memory::fft::plan_storage_bytes(window, 2)?;
    let bins = window / 2 + 1;
    // Window, time buffer, overlap and normalization; per-bin analysis and
    // phase history; shared FFT scratch bounded by two complex windows.
    let buffers = [
        (4, window, size_of::<f32>()),
        (1, bins, size_of::<f32>()),
        (3, bins, size_of::<f64>()),
        (1, bins, size_of::<usize>()),
        (1, bins, 2 * size_of::<f32>()),
        (2, window, 2 * size_of::<f32>()),
    ];
    buffers
        .into_iter()
        .try_fold(plans, |bytes, (count, len, element)| {
            len.checked_mul(count)
                .and_then(|len| len.checked_mul(element))
                .and_then(|additional| bytes.checked_add(additional))
        })
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(invalid)
}
