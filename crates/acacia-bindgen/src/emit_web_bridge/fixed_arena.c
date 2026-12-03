EM_JS(
    uint32_t,
    acacia_web_fixed_arena_js_read,
    (uint32_t page,
     uint32_t word_offset,
     uint32_t expected_generation,
     uint32_t slice_offset,
     uintptr_t destination,
     uint32_t slice_len),
    {
        const host = globalThis.__acaciaFixedArena;
        if (!host) {
            throw new Error("Acacia fixed-field arena host is not installed");
        }
        return host.read(
            page >>> 0,
            word_offset >>> 0,
            expected_generation >>> 0,
            slice_offset >>> 0,
            destination >>> 0,
            slice_len >>> 0) ? 1 : 0;
    });

EM_JS(
    uint32_t,
    acacia_web_fixed_arena_js_write,
    (uint32_t page,
     uint32_t word_offset,
     uint32_t expected_generation,
     uint32_t slice_offset,
     uintptr_t source,
     uint32_t slice_len),
    {
        const host = globalThis.__acaciaFixedArena;
        if (!host) {
            throw new Error("Acacia fixed-field arena host is not installed");
        }
        return host.write(
            page >>> 0,
            word_offset >>> 0,
            expected_generation >>> 0,
            slice_offset >>> 0,
            source >>> 0,
            slice_len >>> 0) ? 1 : 0;
    });

EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_fixed_arena_read(
    uint16_t page,
    uint16_t word_offset,
    uint32_t expected_generation,
    uint32_t slice_offset,
    void* destination,
    uint32_t slice_len)
{
    return acacia_web_fixed_arena_js_read(
        (uint32_t)page,
        (uint32_t)word_offset,
        expected_generation,
        slice_offset,
        (uintptr_t)destination,
        slice_len);
}

EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_fixed_arena_write(
    uint16_t page,
    uint16_t word_offset,
    uint32_t expected_generation,
    uint32_t slice_offset,
    const void* source,
    uint32_t slice_len)
{
    return acacia_web_fixed_arena_js_write(
        (uint32_t)page,
        (uint32_t)word_offset,
        expected_generation,
        slice_offset,
        (uintptr_t)source,
        slice_len);
}
