use acacia_audio_plugin_api::*;
use acacia_bindgen::{emit_c_header::emit_c_header, loader::ApiModel};
use std::{
    fmt::Write as _,
    mem::{align_of, offset_of, size_of},
    process::Command,
};

#[test]
fn c_processor_descriptors_match_the_standalone_rust_sdk() {
    let model = ApiModel::load_workspace(&acacia_bindgen::api_sources::workspace_root()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let header = directory.path().join("acacia.h");
    std::fs::write(header, emit_c_header(&model)).unwrap();
    let mut assertions = String::new();
    macro_rules! layout {
        ($rust:ty, $c:literal, $($field:ident),* $(,)?) => {{
            writeln!(assertions, "_Static_assert(sizeof({}) == {}, \"size\");", $c, size_of::<$rust>()).unwrap();
            writeln!(assertions, "_Static_assert(_Alignof({}) == {}, \"align\");", $c, align_of::<$rust>()).unwrap();
            $(writeln!(assertions, "_Static_assert(offsetof({}, {}) == {}, \"offset\");", $c, stringify!($field), offset_of!($rust, $field)).unwrap();)*
        }};
    }
    layout!(
        FfiAudioEffectParameterInfo,
        "acacia_audio_effect_parameter_info",
        shape,
        float_min,
        float_max,
        float_default,
        int_min,
        int_max,
        int_default,
        data_max_bytes,
        bool_default
    );
    layout!(
        FfiAudioProcessorFormat,
        "acacia_audio_processor_format",
        max_frames,
        channels,
        sample_rate
    );
    layout!(
        FfiAudioEffectParameterValueView,
        "acacia_audio_effect_parameter_value_view",
        kind,
        float_value,
        int_value,
        bool_value,
        data,
        data_len
    );
    layout!(
        FfiAudioProcessorParameter,
        "acacia_audio_processor_parameter",
        info,
        name,
        name_len,
        data_default,
        data_default_len
    );
    layout!(
        FfiAudioProcessorDescriptor,
        "acacia_audio_processor_descriptor",
        abi_version,
        struct_size,
        context,
        create,
        destroy,
        process,
        reset,
        latency_frames,
        tail_frames,
        set_param,
        release_context
    );
    layout!(
        FfiAudioEffectDescriptor,
        "acacia_audio_effect_descriptor",
        processor,
        parameters,
        parameter_count
    );
    layout!(
        FfiAudioSpatializerDescriptor,
        "acacia_audio_spatializer_descriptor",
        processor,
        set_direction
    );
    layout!(
        FfiAudioPluginDescriptor,
        "acacia_audio_plugin_descriptor",
        abi_version,
        struct_size,
        name,
        name_len,
        processors,
        processor_count
    );
    layout!(
        FfiAudioPluginProcessor,
        "acacia_audio_plugin_processor",
        name,
        name_len,
        create_effect,
        create_spatializer
    );
    let source = directory.path().join("layout.c");
    std::fs::write(&source, format!("#include \"acacia.h\"\n{assertions}")).unwrap();
    let output = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args(["-std=c11", "-pedantic-errors", "-Werror", "-fsyntax-only"])
        .arg(source)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
