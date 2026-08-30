#ifndef ACACIA_HOST_H
#define ACACIA_HOST_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ACACIA_HOST_OK 0
#define ACACIA_HOST_ERR_ALREADY_INIT (-1)
#define ACACIA_HOST_ERR_NOT_INIT (-2)
#define ACACIA_HOST_ERR_NULL (-3)
#define ACACIA_HOST_ERR_BOOT (-4)
#define ACACIA_HOST_ERR_TICK (-5)
#define ACACIA_HOST_ERR_SHUTDOWN (-6)

int32_t acacia_host_init(const uint8_t *content_ptr,
                         size_t content_len,
                         const uint8_t *seed_ptr);
int32_t acacia_host_tick(uint64_t delta_ns);
int32_t acacia_host_shutdown(void);
int32_t acacia_host_exit_code(void);

void acacia_host_on_panic(const uint8_t *msg_ptr, size_t msg_len);
void acacia_host_log(uint8_t level, const uint8_t *msg_ptr, size_t msg_len);

struct AcaciaScriptManifest;

/* Firmware may define acacia_host_scripts_manifest itself, or link a generated
 * host that defines it. Returning null boots without scripts. */
const struct AcaciaScriptManifest *acacia_host_scripts_manifest(void);

/* Keep script registry sections when linking by passing -z nostart-stop-gc. */
/* rust_eh_personality is defined only by the no_std link that has no libstd to
 * supply it; a std link keeps libstd's own definition. */

#ifdef __cplusplus
}
#endif

#endif
