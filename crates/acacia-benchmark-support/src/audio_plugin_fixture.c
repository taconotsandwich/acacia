#include "acacia.h"
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

static _Atomic unsigned created, destroyed, released, factories;
typedef struct { uint32_t channels; float gain; } instance;

static uint8_t ACACIA_CALL create(uint8_t *context, const acacia_audio_processor_format *format, uint8_t **out) {
    instance *value = malloc(sizeof(*value));
    if (!value) return 0;
    value->channels = format->channels;
    value->gain = *context;
    *out = (uint8_t *)value;
    atomic_fetch_add(&created, 1);
    return 1;
}

static void ACACIA_CALL destroy(uint8_t *value) {
    free(value);
    atomic_fetch_add(&destroyed, 1);
}

static void ACACIA_CALL release(uint8_t *context) {
    free(context);
    atomic_fetch_add(&released, 1);
}

static uint8_t ACACIA_CALL process(uint8_t *value, float *samples, uint32_t frames) {
    instance *state = (instance *)value;
    for (size_t i = 0; i < (size_t)frames * state->channels; i++) samples[i] *= state->gain;
    return 1;
}

static uint8_t ACACIA_CALL reset(uint8_t *value) { (void)value; return 1; }
static uint8_t ACACIA_CALL direction(uint8_t *value, float azimuth, float elevation) {
    (void)value; (void)azimuth; (void)elevation; return 1;
}

static acacia_audio_processor_descriptor descriptor(uint8_t gain) {
    uint8_t *context = malloc(1);
    if (context) *context = gain;
    atomic_fetch_add(&factories, 1);
    return (acacia_audio_processor_descriptor) {
        .abi_version = AUDIO_PROCESSOR_ABI_VERSION, .struct_size = sizeof(acacia_audio_processor_descriptor),
        .context = context, .create = create, .destroy = destroy,
        .process = process, .reset = reset, .release_context = release,
    };
}

static uint8_t ACACIA_CALL dsp(acacia_audio_effect_descriptor *out) {
#if MODE == 6
    extern int fixture_dependency(void);
    *out = (acacia_audio_effect_descriptor) { .processor = descriptor((uint8_t)fixture_dependency()) };
#else
    *out = (acacia_audio_effect_descriptor) { .processor = descriptor(2) };
#endif
    return out->processor.context != NULL;
}

static uint8_t ACACIA_CALL spatial(acacia_audio_spatializer_descriptor *out) {
    *out = (acacia_audio_spatializer_descriptor) { .processor = descriptor(3), .set_direction = direction };
#if MODE == 2
    out->set_direction = NULL;
#elif MODE == 4
    return 0;
#endif
    return out->processor.context != NULL;
}

static const acacia_audio_plugin_processor processors[] = {
    { .name = (const uint8_t *)"gain", .name_len = 4, .create_effect = dsp },
#if MODE == 3
    { .name = (const uint8_t *)"gain", .name_len = 4, .create_spatializer = spatial },
#else
    { .name = (const uint8_t *)"position", .name_len = 8, .create_spatializer = spatial },
#endif
};

#if MODE == 5
#define MANIFEST_SYMBOL wrong_symbol
#else
#define MANIFEST_SYMBOL acacia_audio_plugin
#endif

const acacia_audio_plugin_descriptor MANIFEST_SYMBOL = {
    .abi_version = AUDIO_PROCESSOR_ABI_VERSION + (MODE == 1),
    .struct_size = sizeof(acacia_audio_plugin_descriptor),
    .name = (const uint8_t *)"fixture", .name_len = 7,
    .processors = processors, .processor_count = 2,
};

__attribute__((destructor)) static void unloaded(void) {
    FILE *file = fopen(PROBE_FILE, "a");
    if (!file) abort();
    fprintf(file, "%u %u %u %u\n", atomic_load(&created), atomic_load(&destroyed), atomic_load(&released), atomic_load(&factories));
    fclose(file);
}
