#include <stdint.h>
#include <emscripten.h>

EMSCRIPTEN_KEEPALIVE int32_t acacia_web_managed_call_0(uintptr_t callback)
{
    return ((int32_t (*)(void))callback)();
}

EMSCRIPTEN_KEEPALIVE int32_t acacia_web_managed_call_2(
    uintptr_t callback, int32_t first, int32_t second)
{
    return ((int32_t (*)(int32_t, int32_t))callback)(first, second);
}

EMSCRIPTEN_KEEPALIVE int32_t acacia_web_managed_call_4(
    uintptr_t callback, int32_t first, int32_t second, int32_t third, int32_t fourth)
{
    return ((int32_t (*)(int32_t, int32_t, int32_t, int32_t))callback)(
        first, second, third, fourth);
}

EMSCRIPTEN_KEEPALIVE int32_t acacia_web_managed_data_load(
    uintptr_t callback, int32_t asset, int32_t asset_length, int64_t type_id,
    int32_t payload, int32_t payload_length)
{
    return ((int32_t (*)(int32_t, int32_t, int64_t, int32_t, int32_t))callback)(
        asset, asset_length, type_id, payload, payload_length);
}

EMSCRIPTEN_KEEPALIVE void acacia_web_managed_free(uintptr_t callback, int32_t pointer)
{
    ((void (*)(int32_t))callback)(pointer);
}
