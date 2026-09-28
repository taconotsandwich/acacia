#include <stdint.h>
void *audio_probe_create(void);
int32_t audio_probe_processing(void *probe, int32_t mode);
uint32_t audio_probe_state(void *probe);
uint64_t audio_probe_samples(void *probe);
int32_t audio_probe_paused(void *probe, int32_t value);
int32_t audio_probe_resume(void *probe);
int32_t audio_probe_read(void *probe);
int32_t audio_probe_secondary(void *probe, int32_t rate);
int32_t audio_probe_switch(void *probe);
int32_t audio_probe_alive(void *probe);
void audio_probe_destroy(void *probe);
