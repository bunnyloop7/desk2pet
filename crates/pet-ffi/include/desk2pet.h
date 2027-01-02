#ifndef DESK2PET_H
#define DESK2PET_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct D2pHandle D2pHandle;

uint32_t d2p_abi_version(void);

uint8_t *d2p_alloc(size_t len);
void d2p_dealloc(uint8_t *ptr, size_t len);
void d2p_buffer_free(uint8_t *ptr, size_t len);

D2pHandle *d2p_engine_new(uint64_t seed,
                          const uint8_t *config_json_ptr, size_t config_json_len,
                          const uint8_t *displays_json_ptr, size_t displays_json_len);
void d2p_engine_free(D2pHandle *handle);

uint8_t *d2p_engine_step_and_render_json(D2pHandle *handle,
                                         const uint8_t *input_json_ptr, size_t input_json_len,
                                         size_t *out_len);
int32_t d2p_engine_update_config_json(D2pHandle *handle,
                                      const uint8_t *config_json_ptr, size_t config_json_len);
int32_t d2p_engine_reset(D2pHandle *handle, uint64_t seed);
uint8_t *d2p_pack_validate_json(const uint8_t *input_json_ptr, size_t input_json_len,
                                size_t *out_len);

#ifdef __cplusplus
}
#endif

#endif
