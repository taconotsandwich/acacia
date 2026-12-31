use super::invalid;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_effects::{
    AudioEffectParameterInfo, AudioEffectParameterShape, AudioEffectParameterValue,
    effects::{MAX_AUDIO_EFFECT_DATA_BYTES, MAX_AUDIO_EFFECT_PARAMETERS},
};
use acacia_audio_plugin_api as sdk;
use acacia_ffi_abi::slice;
use std::borrow::Cow;

/// The parameter entries, after the count and setter checks.
///
/// # Safety
/// `parameters` must be readable for `parameter_count` entries.
unsafe fn input(descriptor: &sdk::FfiAudioEffectDescriptor) -> Result<&[sdk::FfiAudioProcessorParameter], AudioError> {
    if descriptor.parameter_count as usize > MAX_AUDIO_EFFECT_PARAMETERS {
        return Err(invalid("too many processor parameters"));
    }
    if descriptor.parameter_count == 0 {
        return Ok(&[]);
    }
    if descriptor.parameters.is_null() || descriptor.processor.set_param.is_none() {
        return Err(invalid("parameter descriptors and setter are required"));
    }
    // SAFETY: the caller keeps the pointer readable for `parameter_count` entries.
    unsafe { slice(descriptor.parameters, descriptor.parameter_count) }
        .map_err(|_| invalid("parameter descriptors are misaligned"))
}

/// Bytes the copied parameter names and data defaults will hold.
///
/// # Safety
/// As for `descriptors`.
pub(super) unsafe fn storage_bytes(descriptor: &sdk::FfiAudioEffectDescriptor) -> Result<usize, AudioError> {
    // SAFETY: the caller keeps the entries readable, as this function's
    // contract states.
    let input = unsafe { input(descriptor)? };
    let mut storage = input.len() * size_of::<AudioEffectParameterInfo>();
    for parameter in input {
        // SAFETY: the caller keeps each name readable for its length.
        storage += unsafe { bytes(parameter.name, parameter.name_len, 256)? }.len();
        if parameter.info.shape == 3 {
            if parameter.info.data_max_bytes as usize > MAX_AUDIO_EFFECT_DATA_BYTES {
                return Err(invalid("invalid processor data capacity"));
            }
            // SAFETY: the caller keeps each data default readable for its length.
            storage += unsafe {
                bytes(
                    parameter.data_default,
                    parameter.data_default_len,
                    parameter.info.data_max_bytes as usize,
                )?
            }
            .len();
        }
    }
    Ok(storage)
}

/// Copies and validates the parameter descriptors.
///
/// # Safety
/// `parameters` must be readable for `parameter_count` entries, and each
/// entry's name and data default for their lengths.
pub(super) unsafe fn descriptors(
    descriptor: &sdk::FfiAudioEffectDescriptor,
) -> Result<Box<[AudioEffectParameterInfo]>, AudioError> {
    // SAFETY: the caller keeps the entries readable, as this function's
    // contract states.
    let input = unsafe { input(descriptor)? };
    let mut parameters: Vec<AudioEffectParameterInfo> = Vec::with_capacity(input.len());
    for parameter in input {
        // SAFETY: the caller keeps each name readable for its length.
        let name = unsafe { bytes(parameter.name, parameter.name_len, 256)? };
        let name = std::str::from_utf8(name).map_err(|_| invalid("parameter name is not UTF-8"))?;
        if parameters.iter().any(|existing| existing.name == name) {
            return Err(invalid("duplicate parameter name"));
        }
        let info = &parameter.info;
        let shape = match info.shape {
            0 => AudioEffectParameterShape::Float {
                min: info.float_min,
                max: info.float_max,
                default: info.float_default,
            },
            1 => AudioEffectParameterShape::Integer {
                min: info.int_min,
                max: info.int_max,
                default: info.int_default,
            },
            2 if info.bool_default <= 1 => AudioEffectParameterShape::Boolean {
                default: info.bool_default == 1,
            },
            3 if info.data_max_bytes as usize <= MAX_AUDIO_EFFECT_DATA_BYTES => {
                // SAFETY: the caller keeps each data default readable for its length.
                let data = unsafe {
                    bytes(
                        parameter.data_default,
                        parameter.data_default_len,
                        info.data_max_bytes as usize,
                    )?
                };
                AudioEffectParameterShape::Data {
                    max_bytes: info.data_max_bytes as usize,
                    default: Cow::Owned(data.to_vec()),
                }
            }
            _ => return Err(invalid("invalid processor parameter shape or default")),
        };
        let parameter = AudioEffectParameterInfo {
            name: Cow::Owned(name.into()),
            shape,
        };
        parameter.validate()?;
        parameters.push(parameter);
    }
    Ok(parameters.into_boxed_slice())
}

/// # Safety
/// A non-null `pointer` must be readable for `length` bytes for `'a`.
unsafe fn bytes<'a>(pointer: *const u8, length: u32, max: usize) -> Result<&'a [u8], AudioError> {
    let refused = || invalid("invalid processor metadata buffer");
    if length as usize > max {
        return Err(refused());
    }
    // SAFETY: a non-null `pointer` is readable for `length` bytes, as this
    // function's contract states.
    unsafe { slice(pointer, length) }.map_err(|_| refused())
}

pub(super) fn value_storage_bytes(parameters: &[AudioEffectParameterInfo]) -> usize {
    parameters.len() * size_of::<AudioEffectParameterValue<'static>>()
        + parameters
            .iter()
            .map(|parameter| match parameter.shape {
                AudioEffectParameterShape::Data { max_bytes, .. } => max_bytes,
                _ => 0,
            })
            .sum::<usize>()
}

pub(super) fn initial_values(parameters: &[AudioEffectParameterInfo]) -> Vec<AudioEffectParameterValue<'static>> {
    parameters
        .iter()
        .map(|parameter| match &parameter.shape {
            AudioEffectParameterShape::Data { max_bytes, default } => {
                let mut data = Vec::with_capacity(*max_bytes);
                data.extend_from_slice(default);
                AudioEffectParameterValue::Data(Cow::Owned(data))
            }
            _ => acacia_audio_effects::engine::default_value(parameter).into_owned(),
        })
        .collect()
}

pub(super) fn copy_value(destination: &mut AudioEffectParameterValue<'static>, value: AudioEffectParameterValue<'_>) {
    match (destination, value) {
        (AudioEffectParameterValue::Data(Cow::Owned(storage)), AudioEffectParameterValue::Data(bytes)) => {
            storage.clear();
            storage.extend_from_slice(&bytes);
        }
        (destination, value) => *destination = value.into_owned(),
    }
}

pub(super) fn to_ffi(value: &AudioEffectParameterValue<'_>) -> sdk::FfiAudioEffectParameterValueView {
    let mut result = sdk::FfiAudioEffectParameterValueView {
        kind: 0,
        float_value: 0.0,
        int_value: 0,
        bool_value: 0,
        data: std::ptr::null(),
        data_len: 0,
    };
    match value {
        AudioEffectParameterValue::Float(value) => result.float_value = *value,
        AudioEffectParameterValue::Integer(value) => {
            result.kind = 1;
            result.int_value = *value;
        }
        AudioEffectParameterValue::Boolean(value) => {
            result.kind = 2;
            result.bool_value = u8::from(*value);
        }
        AudioEffectParameterValue::Data(value) => {
            result.kind = 3;
            result.data = value.as_ptr();
            result.data_len = value.len() as u32;
        }
    }
    result
}
