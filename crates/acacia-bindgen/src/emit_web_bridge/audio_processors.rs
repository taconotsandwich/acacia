use std::fmt::Write as _;

use crate::loader::ApiModel;
use crate::schema::FunctionDesc;

use super::lowering::{borrowed_fields, borrowed_fields_js};
use super::types::{fixed_type_align, fixed_type_size, web_field_offsets};

pub(super) fn emit_audio_processor_spec(model: &ApiModel, func: &FunctionDesc, out: &mut String) -> bool {
    let (kind, descriptor) = match func.name.as_str() {
        "acacia_audio_processor_register_effect" => ("effect", "AudioEffectDescriptor"),
        "acacia_audio_processor_register_spatializer" => ("spatializer", "AudioSpatializerDescriptor"),
        _ => return false,
    };
    let Some(fields) = web_field_offsets(model, descriptor) else {
        return false;
    };
    let offset = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| field.name == name)
            .map(|(_, offset)| *offset)
    };
    let Some(common) = offset("processor") else {
        return false;
    };
    let Some(size) = fixed_type_size(model, descriptor) else {
        return false;
    };
    if kind == "effect" {
        let (Some(parameters), Some(count), Some(parameter_size), Some(parameter_fields)) = (
            offset("parameters"),
            offset("parameter_count"),
            fixed_type_size(model, "AudioProcessorParameter"),
            web_field_offsets(model, "AudioProcessorParameter"),
        ) else {
            return false;
        };
        let field_offset = |name: &str| {
            parameter_fields
                .iter()
                .find(|(field, _)| field.name == name)
                .map(|(_, offset)| *offset)
        };
        let (Some(name_len), Some(data_len)) = (field_offset("name_len"), field_offset("data_default_len")) else {
            return false;
        };
        let borrows = borrowed_fields_js(&borrowed_fields(model, "AudioProcessorParameter"));
        let align = fixed_type_align(model, "AudioProcessorParameter");
        let _ = writeln!(
            out,
            "    audioProcessor: {{ kind: \"effect\", size: {size}, common: {common}, parameters: {parameters}, count: {count}, parameterSize: {parameter_size}, parameterAlign: {align}, nameLength: {name_len}, dataLength: {data_len}, borrows: {borrows} }},"
        );
    } else {
        let Some(direction) = offset("set_direction") else {
            return false;
        };
        let _ = writeln!(
            out,
            "    audioProcessor: {{ kind: \"spatializer\", size: {size}, common: {common}, direction: {direction} }},"
        );
    }
    true
}
