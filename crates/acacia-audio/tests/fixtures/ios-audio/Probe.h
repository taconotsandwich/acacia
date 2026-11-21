#include <stdint.h>
void *audio_probe_create(void);
void audio_probe_update(void *probe);
int32_t audio_probe_processing(void *probe, int32_t mode);
int32_t audio_probe_voice_processing(void *probe, int32_t echo, int32_t noise, int32_t gain, int32_t keep);
int32_t audio_probe_processing_status(void *probe, int32_t secondary);
uint32_t audio_probe_state(void *probe);
uint64_t audio_probe_samples(void *probe);
int32_t audio_probe_paused(void *probe, int32_t value);
int32_t audio_probe_resume(void *probe);
int32_t audio_probe_read(void *probe);
uint64_t audio_probe_captured(void *probe);
uint64_t audio_probe_read_source_frame(void *probe);
int32_t audio_probe_secondary(void *probe, int32_t rate);
int32_t audio_probe_switch(void *probe);
int32_t audio_probe_alive(void *probe);
void audio_probe_destroy(void *probe);
int32_t audio_probe_device_notifications(void);
int32_t audio_bench_device_notifications(void);
