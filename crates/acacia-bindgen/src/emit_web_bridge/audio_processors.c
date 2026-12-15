/* Callback indices stay in the managed Wasm instance's table. Rust receives
 * opaque context/instance tokens and uses its own static SDK trampolines. */
typedef uint8_t (*acacia_web_create_fn)(uint8_t *, const acacia_audio_processor_format_t *, uint8_t **);
typedef void (*acacia_web_destroy_fn)(uint8_t *);
typedef uint8_t (*acacia_web_process_fn)(uint8_t *, float *, uint32_t);
typedef uint8_t (*acacia_web_reset_fn)(uint8_t *);
typedef uint8_t (*acacia_web_frames_fn)(uint8_t *, uint64_t *);
typedef uint8_t (*acacia_web_parameter_fn)(uint8_t *, uint32_t, const acacia_audio_effect_parameter_value_view_t *);
typedef uint8_t (*acacia_web_direction_fn)(uint8_t *, float, float);

typedef struct {
    acacia_audio_processor_descriptor_t callbacks;
    uint32_t direction;
    uint32_t data_capacity;
} acacia_web_processor_context;

typedef struct {
    const acacia_web_processor_context *context;
    uint8_t *state;
    uint32_t max_frames;
    uint32_t channels;
    acacia_audio_effect_parameter_value_view_t value;
} acacia_web_processor_instance;

EM_JS(void, acacia_web_audio_copy_to_managed, (uintptr_t destination, uintptr_t source, uint32_t bytes), {
    globalThis.__acaciaAudioMemory.toManaged(destination, source, bytes);
});

EM_JS(void, acacia_web_audio_copy_to_rust, (uintptr_t destination, uintptr_t source, uint32_t bytes), {
    globalThis.__acaciaAudioMemory.toRust(destination, source, bytes);
});

EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_processor_context_bytes(void)
{
    return sizeof(acacia_web_processor_context);
}

EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_processor_instance_bytes(
    uint32_t frames, uint32_t channels, uint32_t data_capacity)
{
    if (frames == 0 || channels == 0 || data_capacity > 65536) return 0;
    uint64_t samples = (uint64_t)frames * channels;
    if (samples > (INT32_MAX - sizeof(acacia_web_processor_instance) - data_capacity) / sizeof(float)) return 0;
    return (uint32_t)(sizeof(acacia_web_processor_instance) + samples * sizeof(float) + data_capacity);
}

/* The caller reserves these bytes before allocating. Copying does not transfer
 * the caller's callback context; acceptance is committed by the Rust registry. */
EMSCRIPTEN_KEEPALIVE acacia_web_processor_context *acacia_web_processor_context_copy(
    const acacia_audio_processor_descriptor_t *descriptor, uint32_t direction, uint32_t data_capacity, uint32_t role)
{
    if (!descriptor || descriptor->abi_version != __ACACIA_AUDIO_PROCESSOR_ABI_VERSION__ ||
        descriptor->struct_size != sizeof(*descriptor) ||
        !descriptor->create || !descriptor->destroy ||
        !descriptor->process || !descriptor->reset || data_capacity > 65536 || role > 2 ||
        (role == 1 && !descriptor->set_param) ||
        (role == 2 && (!direction || descriptor->set_param))) return NULL;
    acacia_web_processor_context *context = malloc(sizeof(*context));
    if (!context) return NULL;
    context->callbacks = *descriptor;
    context->direction = direction;
    context->data_capacity = data_capacity;
    return context;
}

EMSCRIPTEN_KEEPALIVE void acacia_web_processor_context_free(acacia_web_processor_context *context, uint32_t accepted)
{
    if (!context) return;
    if (accepted && context->callbacks.release_context)
        ((acacia_web_destroy_fn)(uintptr_t)context->callbacks.release_context)(context->callbacks.context);
    free(context);
}

EMSCRIPTEN_KEEPALIVE acacia_web_processor_instance *acacia_web_processor_create(
    const acacia_web_processor_context *context, uint32_t frames, uint32_t channels, uint32_t sample_rate)
{
    if (!context || sample_rate == 0) return NULL;
    uint32_t bytes = acacia_web_processor_instance_bytes(frames, channels, context->data_capacity);
    if (!bytes) return NULL;
    acacia_web_processor_instance *instance = calloc(1, bytes);
    if (!instance) return NULL;
    instance->context = context;
    instance->max_frames = frames;
    instance->channels = channels;
    acacia_audio_processor_format_t format = { frames, channels, sample_rate };
    uint8_t status = ((acacia_web_create_fn)(uintptr_t)context->callbacks.create)(
        context->callbacks.context, &format, &instance->state);
    if (status != 1 || !instance->state) {
        if (instance->state)
            ((acacia_web_destroy_fn)(uintptr_t)context->callbacks.destroy)(instance->state);
        free(instance);
        return NULL;
    }
    return instance;
}

EMSCRIPTEN_KEEPALIVE void acacia_web_processor_destroy(acacia_web_processor_instance *instance)
{
    if (!instance) return;
    ((acacia_web_destroy_fn)(uintptr_t)instance->context->callbacks.destroy)(instance->state);
    free(instance);
}

EMSCRIPTEN_KEEPALIVE uint8_t acacia_web_processor_process(
    acacia_web_processor_instance *instance, uintptr_t rust_samples, uint32_t frames)
{
    if (!instance || frames > instance->max_frames || (frames != 0 && rust_samples == 0)) return 0;
    if (frames == 0) return 1;
    uint32_t bytes = frames * instance->channels * sizeof(float);
    float *samples = (float *)(instance + 1);
    acacia_web_audio_copy_to_managed((uintptr_t)samples, rust_samples, bytes);
    uint8_t status = ((acacia_web_process_fn)(uintptr_t)instance->context->callbacks.process)(
        instance->state, samples, frames);
    if (status == 1) acacia_web_audio_copy_to_rust(rust_samples, (uintptr_t)samples, bytes);
    return status;
}

EMSCRIPTEN_KEEPALIVE uint8_t acacia_web_processor_reset(acacia_web_processor_instance *instance)
{
    if (!instance) return 0;
    return ((acacia_web_reset_fn)(uintptr_t)instance->context->callbacks.reset)(instance->state);
}

EMSCRIPTEN_KEEPALIVE uint8_t acacia_web_processor_frames(
    acacia_web_processor_instance *instance, uint32_t tail, uintptr_t rust_output)
{
    if (!instance || rust_output == 0 || tail > 1) return 0;
    uint32_t query = tail ? instance->context->callbacks.tail_frames : instance->context->callbacks.latency_frames;
    uint64_t frames = 0;
    uint8_t status = query ? ((acacia_web_frames_fn)(uintptr_t)query)(instance->state, &frames) : 1;
    if (status == 1) acacia_web_audio_copy_to_rust(rust_output, (uintptr_t)&frames, sizeof(frames));
    return status;
}

EMSCRIPTEN_KEEPALIVE uint8_t acacia_web_processor_parameter(
    acacia_web_processor_instance *instance, uint32_t index, uintptr_t rust_value)
{
    if (!instance || rust_value == 0 || !instance->context->callbacks.set_param) return 0;
    acacia_audio_effect_parameter_value_view_t *value = &instance->value;
    acacia_web_audio_copy_to_managed((uintptr_t)value, rust_value, sizeof(*value));
    if (value->kind > 3) return 0;
    if (value->kind == 3) {
        if (value->data_len > instance->context->data_capacity || (value->data_len != 0 && value->data == NULL)) return 0;
        uint8_t *data = (uint8_t *)((float *)(instance + 1) + instance->max_frames * instance->channels);
        if (value->data_len) acacia_web_audio_copy_to_managed((uintptr_t)data, (uintptr_t)value->data, value->data_len);
        value->data = data;
    } else {
        value->data = NULL;
        value->data_len = 0;
    }
    return ((acacia_web_parameter_fn)(uintptr_t)instance->context->callbacks.set_param)(instance->state, index, value);
}

EMSCRIPTEN_KEEPALIVE uint8_t acacia_web_processor_direction(
    acacia_web_processor_instance *instance, float azimuth, float elevation)
{
    if (!instance || !instance->context->direction) return 0;
    return ((acacia_web_direction_fn)(uintptr_t)instance->context->direction)(instance->state, azimuth, elevation);
}
