/// A managed heap with a by-reference output at 64 and a canary after it, whose fake Rust
/// export follows the native drain contract: it writes the required size through the
/// output when that is non-null, and reports the records it holds. The export also changes
/// the canary, so a copy back that reaches past the output is seen restoring the old bytes.
fn drain_script(export: &str, required: i32, records: i32, scenario: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(&format!(
        r#"
const required = {required};
const records = {records};
const managed = new Uint8Array(1 << 16);
const native = new Uint8Array(1 << 16);
const managedView = new DataView(managed.buffer);
const nativeView = new DataView(native.buffer);
const allocations = new Map();
let next = 512;
let outputAllocation = 0;
let writes = true;
const rust = {{
  memory: {{ buffer: native.buffer }},
  acacia_web_bridge_alloc(size, align) {{
    next = Math.ceil(next / align) * align;
    const ptr = next;
    next += size;
    native.fill(0xcc, ptr, ptr + size);
    allocations.set(ptr, size);
    return ptr;
  }},
  acacia_web_bridge_free(ptr, size) {{
    if (allocations.get(ptr) !== size) throw new Error('allocation size changed');
    allocations.delete(ptr);
  }},
  {export}(...callArgs) {{
    const outRequired = callArgs[callArgs.length - 1];
    if (writes && outRequired !== 0) {{
      outputAllocation = allocations.get(outRequired);
      nativeView.setInt32(outRequired, required, true);
      managed.fill(0x55, canary, canaryEnd);
    }}
    return records;
  }},
}};
const bridge = installAcaciaWebBridge(rust);
const invoke = args => bridge.invoke('{export}', () => managed,
  () => {{ throw new Error('unexpected managed allocation'); }}, () => {{}}, args);
const slot = 64;
const canary = 68;
const canaryEnd = 128;
managed.fill(0xaa, canary, canaryEnd);
{scenario}
if (allocations.size !== 0) throw new Error('temporary buffers leaked');
"#
    ));
    script
}

const PROBE: &str = r#"
if (invoke([1, 0n, 0, 0, 0, 0, slot]) !== records) throw new Error('probe count');
const probed = managedView.getInt32(slot, true);
if (probed !== required) throw new Error(`probe reported ${probed} bytes, not ${required}`);
"#;

const DRAIN: &str = r#"
managedView.setInt32(slot, required, true);
if (invoke([1, 0n, 4096, records, 32768, required, slot]) !== records) throw new Error('drain count');
if (managedView.getInt32(slot, true) !== required) throw new Error('drain lost the size');
const smashed = managed.subarray(canary, canaryEnd).findIndex(byte => byte !== 0x55);
if (smashed !== -1) throw new Error(`copied past the 4-byte output, ${records} records, byte ${canary + smashed}`);
if (outputAllocation !== 4) throw new Error(`allocated ${outputAllocation} bytes for the 4-byte output`);
"#;

const UNTOUCHED: &str = r#"
writes = false;
managedView.setInt32(slot, 7, true);
invoke([1, 0n, 0, 0, 0, 0, slot]);
const kept = managedView.getInt32(slot, true);
if (kept !== 7) throw new Error(`untouched output became ${kept}`);
"#;

#[test]
fn trace_drain_reports_its_payload_size_during_the_zero_capacity_probe() {
    run_js_module(&drain_script(
        "acacia_input_read_trace_with_payloads",
        21,
        1,
        PROBE,
    ));
}

#[test]
fn trace_drain_of_several_records_stays_inside_the_size_output() {
    run_js_module(&drain_script(
        "acacia_input_read_trace_with_payloads",
        21,
        3,
        DRAIN,
    ));
}

#[test]
fn an_output_the_export_leaves_untouched_keeps_its_managed_value() {
    run_js_module(&drain_script(
        "acacia_input_read_trace_with_payloads",
        21,
        0,
        UNTOUCHED,
    ));
}

fn full_api_pointer(model: &ApiModel, function: &str, parameter: &str) -> PointerSpec {
    let func = model
        .functions
        .iter()
        .find(|func| func.name == function)
        .unwrap_or_else(|| panic!("{function} is not in the API"));
    let index = func
        .params
        .iter()
        .position(|param| param.name == parameter)
        .unwrap_or_else(|| panic!("{function} has no {parameter}"));
    pointer_spec(model, func, index, &func.params[index])
        .unwrap_or_else(|| panic!("{function}.{parameter} is not a pointer"))
}

#[test]
fn full_api_outputs_after_a_buffer_length_are_one_value() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    for (function, parameter) in [
        ("acacia_events_drain", "out_info"),
        ("acacia_input_read_control_custom", "out_required"),
        ("acacia_input_fixed_reader_sample", "out_tick"),
        ("acacia_input_fixed_reader_sample", "out_overrun"),
        ("acacia_input_fixed_reader_sample", "out_payload_required"),
        ("acacia_input_read_trace_with_payloads", "out_payload_required"),
        ("acacia_input_get_value_custom", "out_required"),
        ("acacia_input_read_history_with_payloads", "out_payload_required"),
        ("acacia_input_provider_take_maps", "out_user"),
        ("acacia_input_binding_overrides_save", "out_summary"),
        ("acacia_input_binding_overrides_parse", "out_summary"),
        ("acacia_nav3d_find_path", "out_count"),
        ("acacia_nav3d_find_path", "out_is_complete"),
        ("acacia_nav3d_find_path", "out_total_length"),
        ("acacia_nav3d_path_handle_try_take", "out_count"),
        ("acacia_nav_agent3d_get_path", "out_total_length"),
        ("acacia_nav_agent2d_get_path", "out_total_length"),
        ("acacia_nav3d_tiled_query_find_path", "out_total_length"),
        ("acacia_entity_add_instance", "out_index"),
        ("acacia_compute_buffer_create", "out_handle"),
        ("acacia_particle_system3d_get_particles", "out_count"),
        ("acacia_particle_system3d_set_particles", "out_written"),
        ("acacia_particle_system3d_emit_with", "params"),
        ("acacia_particle_system3d_set_parameter", "value"),
        ("acacia_particle_system3d_get_parameter", "out"),
        ("acacia_particle_system3d_has_parameter", "out_has"),
        ("acacia_particle_system3d_reset_parameter", "out_removed"),
        ("acacia_collision_preset_get", "membership"),
        ("acacia_collision_preset_get", "mask"),
        ("acacia_audio_mixer_find_bus", "out"),
        ("acacia_audio_vca_find", "out"),
        ("acacia_tilemap2d_tile_property_string", "out_len"),
        ("acacia_tilemap2d_tile_property_string", "out_found"),
        ("acacia_tilemap3d_get_used_cells", "out_count"),
        ("acacia_shape_outline_find_nearest", "out_distance"),
    ] {
        let pointer = full_api_pointer(&model, function, parameter);
        assert_eq!(pointer.length_param, None, "{function}.{parameter}");
    }
}

#[test]
fn full_api_arrays_away_from_their_length_declare_it() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    for (function, parameter, length) in [
        ("acacia_entity_destroy_batch", "entities", "count"),
        ("acacia_entity_set_parent_batch", "parents", "count"),
        ("acacia_entity_get_children_batch", "out_children", "count"),
        ("acacia_transform3d_get_position_batch", "out", "count"),
        ("acacia_transform2d_get_rotation_batch", "out", "count"),
        ("acacia_collections_kd_tree3d_build", "points", "count"),
        ("acacia_node_find_tags_batch", "offsets", "count"),
        ("acacia_node_find_tags_batch", "out", "count"),
        ("acacia_save_write", "metadata_keys", "metadata_count"),
        ("acacia_save_write_async", "metadata_keys", "metadata_count"),
        ("acacia_water_sample", "positions", "count"),
    ] {
        let func = model
            .functions
            .iter()
            .find(|func| func.name == function)
            .unwrap();
        let pointer = full_api_pointer(&model, function, parameter);
        let declared = pointer
            .length_param
            .map(|index| func.params[index].name.as_str());
        assert_eq!(declared, Some(length), "{function}.{parameter}");
    }
    let tags = full_api_pointer(&model, "acacia_node_find_tags_batch", "out");
    assert!(tags.length_multiplier.is_some());
}

#[test]
fn full_api_capacity_buffers_cover_their_capacity() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    for (function, parameter, capacity, element_size) in [
        ("acacia_shadow_caster_get", "buf", "cap", 8),
        ("acacia_nav3d_bake_tiled_copy_bytes", "out_buf", "buf_cap", 1),
        ("acacia_terrain3d_sample_splat", "out_weights", "max_weights", 4),
    ] {
        let func = model
            .functions
            .iter()
            .find(|func| func.name == function)
            .unwrap();
        let pointer = full_api_pointer(&model, function, parameter);
        let paired = pointer
            .length_param
            .map(|index| func.params[index].name.as_str());
        assert_eq!(paired, Some(capacity), "{function}.{parameter}");
        assert_eq!(pointer.element_size, element_size, "{function}.{parameter}");
    }
}

/// The loader cannot tell these from one value: nothing in a signature says how many elements
/// native reads or writes. Each count comes from the native function.
#[test]
fn full_api_fixed_arrays_cover_every_element() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    for (function, parameter, bytes) in [
        ("acacia_lightmap_data_values", "out_dimensions", 8),
        ("acacia_probe_volume_data_values", "out_dimensions", 12),
        ("acacia_reflection_probe_data_values", "out_dimensions", 8),
        ("acacia_shape_outline_evaluate", "out_xy", 8),
        ("acacia_asset_reload_ref", "asset_id_ptr", 16),
        ("acacia_mesh_asset_bounds", "out_ptr", 24),
        ("acacia_material_asset_base_color", "out_ptr", 16),
        ("acacia_material_diffusion_profile_values", "out_ptr", 40),
        ("acacia_input_text_composition", "out_selection", 8),
        ("acacia_input_device_glyph", "out_glyph", 16),
        ("acacia_input_binding_glyph", "out_glyph", 16),
        ("acacia_input_provider_display", "glyph", 16),
        ("acacia_node_load_get_node_id", "out", 16),
        ("acacia_terrain2d_get_local_bounds", "out_bounds", 16),
        ("acacia_terrain2d_get_profile", "out_value", 16),
        ("acacia_terrain2d_set_profile", "value", 16),
        ("acacia_tilemap3d_get_cell_bounds", "out_bounds", 24),
        ("acacia_tilemap3d_tile_data_get_cell_bounds", "out_bounds", 24),
        ("acacia_tilemap3d_world_to_tile", "out_cell", 12),
        ("acacia_tilemap3d_local_to_tile", "out_cell", 12),
        ("acacia_tilemap3d_raycast", "out_cell", 12),
        ("acacia_tilemap3d_raycast", "out_normal", 12),
        ("acacia_tilemap3d_tile_data_raycast", "out_cell", 12),
        ("acacia_tilemap3d_tile_data_raycast", "out_normal", 12),
    ] {
        let pointer = full_api_pointer(&model, function, parameter);
        assert_eq!(pointer.length_param, None, "{function}.{parameter}");
        assert_eq!(pointer.fixed_bytes, Some(bytes), "{function}.{parameter}");
    }
}

fn load_params(params: &str) -> Result<ApiModel, crate::loader::LoadError> {
    ApiModel::load_str(&format!(
        r#"
[[types]]
name = "u32"
kind = "primitive"

[[types]]
name = "i32"
kind = "primitive"

[[functions]]
name = "acacia_shape"
returns = "void"
params = [{params}]
"#
    ))
}

#[test]
fn a_pointer_that_cannot_say_what_length_it_has_is_rejected() {
    use crate::loader::LoadError::{
        InvalidWebFixedElements, InvalidWebLength, UndeclaredWebPointerLength,
    };

    for params in [
        // The length directly follows only one of these two pointers.
        r#"{ name = "entities", type = "*const u32" }, { name = "out_values", type = "*mut u32" }, { name = "count", type = "i32" }"#,
        // No pointer directly precedes this length, so nothing owns it.
        r#"{ name = "count", type = "i32" }, { name = "points", type = "*const u32" }"#,
        r#"{ name = "cap", type = "i32" }, { name = "points", type = "*const u32" }"#,
        r#"{ name = "buf_cap", type = "i32" }, { name = "points", type = "*const u32" }"#,
    ] {
        let error = load_params(params).err().unwrap();
        assert!(
            matches!(error, UndeclaredWebPointerLength { .. }),
            "{params}: {error}"
        );
    }
    for params in [
        r#"{ name = "points", type = "*const u32", web_length = "missing" }"#,
        r#"{ name = "value", type = "u32", web_length = "value" }"#,
    ] {
        let error = load_params(params).err().unwrap();
        assert!(matches!(error, InvalidWebLength { .. }), "{params}: {error}");
    }
    for params in [
        r#"{ name = "out", type = "*mut u32", web_fixed_elements = 0 }"#,
        r#"{ name = "value", type = "u32", web_fixed_elements = 2 }"#,
        r#"{ name = "out", type = "*mut u32", web_fixed_elements = 2, web_single_value = true }"#,
    ] {
        let error = load_params(params).err().unwrap();
        assert!(
            matches!(error, InvalidWebFixedElements { .. }),
            "{params}: {error}"
        );
    }
}

#[test]
fn a_pointer_with_a_settled_shape_loads() {
    for params in [
        // The size output after a buffer and its capacity: the reported drain shape.
        r#"{ name = "out_ptr", type = "*mut u32" }, { name = "out_capacity", type = "i32" }, { name = "out_required", type = "*mut i32" }"#,
        // No length at all.
        r#"{ name = "user", type = "i32" }, { name = "out_value", type = "*mut u32" }"#,
        // Each declaration settles one of the shapes above.
        r#"{ name = "entities", type = "*const u32", web_length = "count" }, { name = "out_values", type = "*mut u32" }, { name = "count", type = "i32" }"#,
        r#"{ name = "count", type = "i32" }, { name = "out_handle", type = "*mut u32", web_single_value = true }"#,
        r#"{ name = "out_size", type = "*mut u32", web_fixed_elements = 2 }, { name = "out_ptr", type = "*mut u32" }, { name = "out_len", type = "i32" }"#,
    ] {
        load_params(params).unwrap_or_else(|error| panic!("{params}: {error}"));
    }
}

#[test]
fn undeclared_web_length_prefers_earlier_unclaimed_length_over_later_lengths() {
    use crate::loader::LoadError::UndeclaredWebPointerLength;

    let error = load_params(concat!(
        r#"{ name = "cap", type = "i32" }, "#,
        r#"{ name = "points", type = "*const u32" }, "#,
        r#"{ name = "tag", type = "i32" }, "#,
        r#"{ name = "len", type = "i32" }"#,
    ))
    .err()
    .unwrap();
    assert!(
        matches!(error, UndeclaredWebPointerLength { ref length, .. } if length == "cap"),
        "{error}"
    );

    let error = load_params(concat!(
        r#"{ name = "first", type = "*const u32" }, "#,
        r#"{ name = "first_len", type = "i32" }, "#,
        r#"{ name = "points", type = "*const u32" }, "#,
        r#"{ name = "tag", type = "i32" }, "#,
        r#"{ name = "len", type = "i32" }"#,
    ))
    .err()
    .unwrap();
    assert!(
        matches!(error, UndeclaredWebPointerLength { ref length, .. } if length == "len"),
        "{error}"
    );
}

#[test]
fn nested_non_string_pointer_is_marked_unsupported_and_refused() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "u32"
kind = "primitive"

[[functions]]
name = "acacia_nested_pointer"
returns = "void"
params = [
    { name = "out_ptr", type = "*mut *const u32" },
]
"#,
    )
    .unwrap();

    let mut script = emit_web_bridge_js(&model);
    let spec = js_function_spec(&script, "acacia_nested_pointer");
    assert!(
        spec.contains(
            concat!(
                r#"{ kind: "ptr", inner: "u32", size: 4, align: 4, "#,
                r#"mutable: true, pointerDepth: 2, lengthParam: null, unsupported: true },"#,
            )
        ),
        "{spec}"
    );

    script.push_str(
        r#"
let called = false;
const rust = {
  memory: { buffer: new ArrayBuffer(4096) },
  acacia_web_bridge_alloc() { return 512; },
  acacia_web_bridge_free() {},
  acacia_nested_pointer() { called = true; },
};
const bridge = installAcaciaWebBridge(rust);
let message = 'the call succeeded';
try {
  bridge.invoke('acacia_nested_pointer', () => new Uint8Array(4096), () => 0, () => {}, [64]);
} catch (error) {
  message = error.message;
}
if (!message.includes('does not support browser call acacia_nested_pointer')) throw new Error(message);
if (called) throw new Error('the refused call reached Rust');
"#,
    );
    run_js_module(&script);
}
