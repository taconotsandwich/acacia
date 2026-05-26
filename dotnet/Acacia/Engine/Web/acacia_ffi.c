#include <emscripten.h>
#include <stdint.h>

typedef uint64_t AcaciaEntity;
typedef uint64_t AcaciaTypeId;

EM_JS(int32_t, acacia_js_i0, (const char *name), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), []);
});

EM_JS(uint64_t, acacia_js_u640, (const char *name), {
    return globalThis.__acaciaDotnetToEngine.callU64(UTF8ToString(name), []);
});

EM_JS(uint64_t, acacia_js_u64_u32, (const char *name, uint32_t value), {
    return globalThis.__acaciaDotnetToEngine.callU64(UTF8ToString(name), [value]);
});

EM_JS(uint8_t, acacia_js_b0, (const char *name), {
    return globalThis.__acaciaDotnetToEngine.callByte(UTF8ToString(name), []);
});

EM_JS(uint8_t, acacia_js_b_u64, (const char *name, uint64_t value), {
    return globalThis.__acaciaDotnetToEngine.callByte(UTF8ToString(name), [value]);
});

EM_JS(int32_t, acacia_js_i_u64, (const char *name, uint64_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [value]);
});

EM_JS(int32_t, acacia_js_status_u64, (const char *name, uint64_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [value]);
});

EM_JS(uint8_t, acacia_js_b_bytes, (const char *name, const uint8_t *ptr, int32_t len), {
    return globalThis.__acaciaDotnetToEngine.callBytesByte(UTF8ToString(name), ptr, len);
});

EM_JS(int32_t, acacia_js_i_bytes, (const char *name, const uint8_t *ptr, int32_t len), {
    return globalThis.__acaciaDotnetToEngine.callBytesI(UTF8ToString(name), ptr, len);
});

EM_JS(int32_t, acacia_js_i_out, (const char *name, uint8_t *out_ptr, int32_t out_len), {
    return globalThis.__acaciaDotnetToEngine.callOutI(UTF8ToString(name), out_ptr, out_len);
});

EM_JS(int32_t, acacia_js_i_u64_out, (const char *name, uint64_t entity, uint8_t *out_ptr, int32_t out_len), {
    return globalThis.__acaciaDotnetToEngine.callU64OutI(UTF8ToString(name), entity, out_ptr, out_len);
});

EM_JS(int32_t, acacia_js_i_u64_i, (const char *name, uint64_t entity, int32_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [entity, value]);
});

EM_JS(int32_t, acacia_js_status_u64_b, (const char *name, uint64_t entity, uint8_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [entity, value]);
});

EM_JS(int32_t, acacia_js_status_u64_in, (const char *name, uint64_t entity, const uint8_t *ptr, int32_t len), {
    return globalThis.__acaciaDotnetToEngine.callU64InI(UTF8ToString(name), entity, ptr, len);
});

EM_JS(int32_t, acacia_js_status_u64_u32_u32, (const char *name, uint64_t id, uint32_t a, uint32_t b), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [id, a, b]);
});

EM_JS(int32_t, acacia_js_status_u64_i32, (const char *name, uint64_t id, int32_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [id, value]);
});

EM_JS(int32_t, acacia_js_status_u64_byte, (const char *name, uint64_t id, uint8_t value), {
    return globalThis.__acaciaDotnetToEngine.callI(UTF8ToString(name), [id, value]);
});

EM_JS(int32_t, acacia_js_script_register_type, (uint64_t type_id, const uint8_t *name_ptr, int32_t name_len, uint8_t callback_mask), {
    return globalThis.__acaciaDotnetToEngine.callTypeBytesI("acacia_script_register_type", type_id, name_ptr, name_len, [callback_mask]);
});

EM_JS(int32_t, acacia_js_data_register_type, (uint64_t type_id, const uint8_t *name_ptr, int32_t name_len), {
    return globalThis.__acaciaDotnetToEngine.callTypeBytesI("acacia_data_register_type", type_id, name_ptr, name_len, []);
});

EM_JS(int32_t, acacia_js_script_required, (uint64_t type_id, const uint8_t *ids_ptr, int32_t count), {
    return globalThis.__acaciaDotnetToEngine.callRequiredComponents(type_id, ids_ptr, count);
});

EM_JS(int32_t, acacia_js_get_name, (uint64_t entity, uint8_t *out_ptr, int32_t out_len), {
    return globalThis.__acaciaDotnetToEngine.callU64OutDynamicI("acacia_entity_get_name", entity, out_ptr, out_len);
});

EM_JS(uint64_t, acacia_js_u64_u64_i, (const char *name, uint64_t entity, int32_t index), {
    return globalThis.__acaciaDotnetToEngine.callU64(UTF8ToString(name), [entity, index]);
});

EM_JS(uint64_t, acacia_js_save_write_async, (uint32_t slot, uint32_t schema, const uint8_t *data, uint32_t data_len, const uint8_t *keys, const uint8_t *values, uint32_t count), {
    return globalThis.__acaciaDotnetToEngine.saveWriteAsync(slot, schema, data, data_len, keys, values, count);
});

EM_JS(int32_t, acacia_js_save_take, (uint64_t handle, uint8_t *out_buf, uint32_t buf_len, uint8_t *out_written, uint8_t *out_schema, uint8_t *out_bool), {
    return globalThis.__acaciaDotnetToEngine.saveTake(handle, out_buf, buf_len, out_written, out_schema, out_bool);
});

EM_JS(void, acacia_js_debug_log, (uint8_t level, const uint8_t *msg_ptr, int32_t msg_len, const uint8_t *category_ptr, int32_t category_len, const uint8_t *file_ptr, int32_t file_len, uint32_t line, uint64_t context_entity), {
    globalThis.__acaciaDotnetToEngine.debugLog(level, msg_ptr, msg_len, category_ptr, category_len, file_ptr, file_len, line, context_entity);
});

int32_t acacia_field_map_load(const uint8_t *path_ptr, int32_t path_len)
{
    return acacia_js_i_bytes(__func__, path_ptr, path_len);
}

int32_t acacia_script_register_type(AcaciaTypeId type_id, const uint8_t *name_ptr, int32_t name_len, uint8_t callback_mask)
{
    return acacia_js_script_register_type(type_id, name_ptr, name_len, callback_mask);
}

int32_t acacia_script_register_field_blob(AcaciaTypeId type_id, uint32_t blob_size, uint32_t blob_alignment)
{
    return acacia_js_status_u64_u32_u32(__func__, type_id, blob_size, blob_alignment);
}

int32_t acacia_script_set_execution_order(AcaciaTypeId type_id, int32_t order)
{
    return acacia_js_status_u64_i32(__func__, type_id, order);
}

int32_t acacia_script_set_required_components(AcaciaTypeId type_id, const uint8_t *component_ids, int32_t count)
{
    return acacia_js_script_required(type_id, component_ids, count);
}

int32_t acacia_script_set_disallow_multiple(AcaciaTypeId type_id, uint8_t disallow)
{
    return acacia_js_status_u64_byte(__func__, type_id, disallow);
}

int32_t acacia_data_register_type(uint64_t type_id, const uint8_t *name_ptr, int32_t name_len)
{
    return acacia_js_data_register_type(type_id, name_ptr, name_len);
}

uint8_t acacia_entity_is_alive(AcaciaEntity entity)
{
    return acacia_js_b_u64(__func__, entity);
}

uint8_t acacia_entity_get_active(AcaciaEntity entity)
{
    return acacia_js_b_u64(__func__, entity);
}

int32_t acacia_entity_set_active(AcaciaEntity entity, uint8_t active)
{
    return acacia_js_status_u64_b(__func__, entity, active);
}

int32_t acacia_entity_get_name(AcaciaEntity entity, uint8_t *out_buf, int32_t buf_len)
{
    return acacia_js_get_name(entity, out_buf, buf_len);
}

int32_t acacia_entity_get_child_count(AcaciaEntity entity)
{
    return acacia_js_i_u64(__func__, entity);
}

AcaciaEntity acacia_entity_get_child(AcaciaEntity entity, int32_t index)
{
    return acacia_js_u64_u64_i(__func__, entity, index);
}

int32_t acacia_entity_get_position_2d(AcaciaEntity entity, uint8_t *out_ptr)
{
    return acacia_js_i_u64_out(__func__, entity, out_ptr, 8);
}

int32_t acacia_entity_set_position_2d(AcaciaEntity entity, const uint8_t *position)
{
    return acacia_js_status_u64_in(__func__, entity, position, 8);
}

int32_t acacia_entity_get_global_position_2d(AcaciaEntity entity, uint8_t *out_ptr)
{
    return acacia_js_i_u64_out(__func__, entity, out_ptr, 8);
}

uint8_t acacia_node_is_node(AcaciaEntity entity)
{
    return acacia_js_b_u64(__func__, entity);
}

int32_t acacia_node_get_root_count(void)
{
    return acacia_js_i0(__func__);
}

int32_t acacia_node_get_roots(uint8_t *out_buf, int32_t buf_len)
{
    return acacia_js_i_out(__func__, out_buf, buf_len * 8);
}

uint8_t acacia_input_has_keyboard(void)
{
    return acacia_js_b0(__func__);
}

uint8_t acacia_input_has_mouse(void)
{
    return acacia_js_b0(__func__);
}

uint8_t acacia_input_keyboard_is_down(const uint8_t *key_ptr, int32_t key_len)
{
    return acacia_js_b_bytes(__func__, key_ptr, key_len);
}

uint8_t acacia_input_keyboard_is_held(const uint8_t *key_ptr, int32_t key_len)
{
    return acacia_js_b_bytes(__func__, key_ptr, key_len);
}

uint8_t acacia_input_keyboard_is_up(const uint8_t *key_ptr, int32_t key_len)
{
    return acacia_js_b_bytes(__func__, key_ptr, key_len);
}

uint8_t acacia_input_mouse_is_down(const uint8_t *button_ptr, int32_t button_len)
{
    return acacia_js_b_bytes(__func__, button_ptr, button_len);
}

uint8_t acacia_input_mouse_is_held(const uint8_t *button_ptr, int32_t button_len)
{
    return acacia_js_b_bytes(__func__, button_ptr, button_len);
}

uint8_t acacia_input_mouse_is_up(const uint8_t *button_ptr, int32_t button_len)
{
    return acacia_js_b_bytes(__func__, button_ptr, button_len);
}

int32_t acacia_input_mouse_position(uint8_t *out_ptr)
{
    return acacia_js_i_out(__func__, out_ptr, 8);
}

int32_t acacia_input_mouse_delta(uint8_t *out_ptr)
{
    return acacia_js_i_out(__func__, out_ptr, 8);
}

int32_t acacia_input_mouse_scroll_delta(uint8_t *out_ptr)
{
    return acacia_js_i_out(__func__, out_ptr, 8);
}

int32_t acacia_window_get_width(void)
{
    return acacia_js_i0(__func__);
}

int32_t acacia_window_get_height(void)
{
    return acacia_js_i0(__func__);
}

int32_t acacia_sprite_renderer_set_sprite(AcaciaEntity entity, const uint8_t *asset_id_ptr)
{
    return acacia_js_status_u64_in(__func__, entity, asset_id_ptr, 16);
}

int32_t acacia_sprite_renderer_get_sprite(AcaciaEntity entity, uint8_t *out_asset_id_ptr)
{
    return acacia_js_i_u64_out(__func__, entity, out_asset_id_ptr, 16);
}

int32_t acacia_sprite_renderer_set_flip_x(AcaciaEntity entity, uint8_t flip)
{
    return acacia_js_status_u64_b(__func__, entity, flip);
}

uint8_t acacia_sprite_renderer_get_flip_x(AcaciaEntity entity)
{
    return acacia_js_b_u64(__func__, entity);
}

uint64_t acacia_save_write_async(uint32_t slot_index, uint32_t schema_version, const uint8_t *data, uint32_t data_len, const uint8_t *metadata_keys, const uint8_t *metadata_values, uint32_t metadata_count)
{
    return acacia_js_save_write_async(slot_index, schema_version, data, data_len, metadata_keys, metadata_values, metadata_count);
}

uint64_t acacia_save_read_async(uint32_t slot_index)
{
    return acacia_js_u64_u32(__func__, slot_index);
}

uint64_t acacia_save_list_slots_async(void)
{
    return acacia_js_u640(__func__);
}

uint64_t acacia_save_delete_async(uint32_t slot_index)
{
    return acacia_js_u64_u32(__func__, slot_index);
}

uint64_t acacia_save_exists_async(uint32_t slot_index)
{
    return acacia_js_u64_u32(__func__, slot_index);
}

uint8_t acacia_save_async_is_complete(uint64_t handle)
{
    return acacia_js_b_u64(__func__, handle);
}

int32_t acacia_save_async_dispose(uint64_t handle)
{
    return acacia_js_status_u64(__func__, handle);
}

int32_t acacia_save_async_take(uint64_t handle, uint8_t *out_buf, uint32_t buf_len, uint8_t *out_written, uint8_t *out_schema_version, uint8_t *out_bool)
{
    return acacia_js_save_take(handle, out_buf, buf_len, out_written, out_schema_version, out_bool);
}

void acacia_debug_log(uint8_t level, const uint8_t *msg_ptr, int32_t msg_len, const uint8_t *category_ptr, int32_t category_len, const uint8_t *file_ptr, int32_t file_len, uint32_t line, uint64_t context_entity)
{
    acacia_js_debug_log(level, msg_ptr, msg_len, category_ptr, category_len, file_ptr, file_len, line, context_entity);
}

int32_t acacia_get_last_error(uint8_t *buf, int32_t buf_len)
{
    return acacia_js_i_out(__func__, buf, buf_len);
}

void acacia_clear_error(void)
{
    acacia_js_i0(__func__);
}
