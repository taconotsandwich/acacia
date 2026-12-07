#include "layout.h"
#include <acl/core/sample_rounding_policy.h>
#include <acl/core/track_writer.h>
#include <acl/decompression/decompress.h>
#include <memory>
#include <new>
#include <rtm/vector4f.h>

static_assert(sizeof(acl::acl_impl::raw_buffer_header) == 8);
static_assert(sizeof(acl::acl_impl::tracks_header) == 24);
static_assert(sizeof(acl::acl_impl::scalar_tracks_header) == 20);
static_assert(sizeof(acl::acl_impl::track_metadata) == 1);
static_assert(static_cast<uint16_t>(acl::compressed_tracks_version16::latest) == 10);
static_assert(offsetof(acl::acl_impl::tracks_header, misc_packed) == 20);
static_assert(offsetof(acl::acl_impl::scalar_tracks_header, track_animated_values) == 16);
#if defined(__wasm32__) && !defined(__wasi__)
extern "C" void *acacia_acl_wasm_alloc(size_t size, size_t align) noexcept;
extern "C" void acacia_acl_wasm_free(void *ptr, size_t size,
                                     size_t align) noexcept;
#endif
namespace {
void *alloc_aligned(size_t size, size_t align) {
#if defined(__wasm32__) && !defined(__wasi__)
  return acacia_acl_wasm_alloc(size ? size : 1, align);
#else
  (void)align;
  return ::operator new(size ? size : 1, std::align_val_t(64));
#endif
}
void free_aligned(void *pointer, size_t size, size_t align) noexcept {
#if defined(__wasm32__) && !defined(__wasi__)
  acacia_acl_wasm_free(pointer, size ? size : 1, align);
#else
  (void)size;
  (void)align;
  ::operator delete(pointer, std::align_val_t(64));
#endif
}
struct Settings : acl::default_scalar_decompression_settings {
  static constexpr acl::compressed_tracks_version16 version_supported() {
    return acl::compressed_tracks_version16::v02_01_00;
  }
  static constexpr bool is_wrapping_supported() { return false; }
};
struct Writer : acl::track_writer {
  float *output;
  explicit Writer(float *value) : output(value) {}
  void RTM_SIMD_CALL write_float1(uint32_t, rtm::scalarf_arg0 value) {
    output[0] = rtm::scalar_cast(value);
  }
  void RTM_SIMD_CALL write_float2(uint32_t, rtm::vector4f_arg0 value) {
    rtm::vector_store(value, output);
  }
  void RTM_SIMD_CALL write_float3(uint32_t, rtm::vector4f_arg0 value) {
    rtm::vector_store(value, output);
  }
  void RTM_SIMD_CALL write_float4(uint32_t, rtm::vector4f_arg0 value) {
    rtm::vector_store(value, output);
  }
};
struct Decoder {
  uint8_t *bytes;
  size_t length;
  Decoder(const uint8_t *source, size_t size)
      : bytes(static_cast<uint8_t *>(alloc_aligned(size, 64))), length(size) {
    if (bytes)
      std::memcpy(bytes, source, size);
  }
  ~Decoder() { free_aligned(bytes, length, 64); }
  Decoder(const Decoder &) = delete;
  const acl::compressed_tracks &tracks() const noexcept {
    return *reinterpret_cast<const acl::compressed_tracks *>(bytes);
  }
  bool key(uint32_t index, float *output) const noexcept {
    if (!output || index >= tracks().get_num_samples_per_track())
      return false;
    acl::decompression_context<Settings> context;
    if (!context.initialize(tracks()))
      return false;
    Writer writer(output);
    context.seek(float(index), acl::sample_rounding_policy::floor);
    context.decompress_tracks(writer);
    return true;
  }
};
Decoder *create_decoder(const uint8_t *bytes, size_t length) {
#if defined(__wasm32__) && !defined(__wasi__)
  void *storage = acacia_acl_wasm_alloc(sizeof(Decoder), alignof(Decoder));
  if (!storage)
    return nullptr;
  auto *decoder = new (storage) Decoder(bytes, length);
  if (!decoder->bytes) {
    decoder->~Decoder();
    acacia_acl_wasm_free(storage, sizeof(Decoder), alignof(Decoder));
    return nullptr;
  }
  return decoder;
#else
  return new Decoder(bytes, length);
#endif
}
void destroy_decoder(Decoder *decoder) noexcept {
  if (!decoder)
    return;
#if defined(__wasm32__) && !defined(__wasi__)
  decoder->~Decoder();
  acacia_acl_wasm_free(decoder, sizeof(Decoder), alignof(Decoder));
#else
  delete decoder;
#endif
}
struct DecoderDeleter {
  void operator()(Decoder *decoder) const noexcept { destroy_decoder(decoder); }
};
} // namespace
extern "C" void *acacia_acl_create(const uint8_t *bytes,
                                   size_t length) noexcept {
  if (!acacia_acl::validate(bytes, length))
    return nullptr;
#if defined(__cpp_exceptions)
  try {
#endif
    std::unique_ptr<Decoder, DecoderDeleter> decoder(
        create_decoder(bytes, length));
    if (!decoder || decoder->tracks().is_valid(true).any())
      return nullptr;
    const uint32_t count = decoder->tracks().get_num_samples_per_track();
    const uint32_t components = bytes[15] + 1;
    for (uint32_t index = 0; index < count; ++index) {
      float values[4] = {};
      if (!decoder->key(index, values))
        return nullptr;
      for (uint32_t component = 0; component < components; ++component)
        if (!std::isfinite(values[component]))
          return nullptr;
    }
    return decoder.release();
#if defined(__cpp_exceptions)
  } catch (...) {
    return nullptr;
  }
#endif
}
extern "C" void acacia_acl_destroy(void *handle) noexcept {
  destroy_decoder(static_cast<Decoder *>(handle));
}
extern "C" const uint8_t *acacia_acl_data(const void *handle) noexcept {
  return handle ? static_cast<const Decoder *>(handle)->bytes : nullptr;
}
extern "C" size_t acacia_acl_size(const void *handle) noexcept {
  return handle ? static_cast<const Decoder *>(handle)->length : 0;
}
extern "C" bool acacia_acl_key(const void *handle, uint32_t index,
                               float *output) noexcept {
  return handle && static_cast<const Decoder *>(handle)->key(index, output);
}
#if defined(ACACIA_ACL_AUTHORING)
#include <acl/compression/compress.h>
#include <acl/compression/track_array.h>
#if defined(__wasm32__) && !defined(__wasi__)
void operator delete(void *, size_t) noexcept {}
#endif
namespace {
struct Allocator : acl::iallocator {
  void *allocate(size_t size, size_t alignment = 16) override {
    if (alignment > 64) {
#if defined(__cpp_exceptions)
      throw std::bad_alloc();
#else
      return nullptr;
#endif
    }
    return alloc_aligned(size, 64);
  }
  void deallocate(void *pointer, size_t size) override {
    free_aligned(pointer, size, 64);
  }
};
template <acl::track_type8 Type>
void *encode(const float *values, uint32_t count, float precision) {
  Allocator allocator;
  acl::track_desc_scalarf description;
  description.output_index = 0;
  description.precision = precision;
  auto track =
      acl::track_typed<Type>::make_reserve(description, allocator, count, 1.0F);
  for (uint32_t index = 0; index < count; ++index) {
    std::memcpy(&track[index], values + index * 4, sizeof(track[index]));
  }
  acl::track_array_typed<Type> tracks(allocator, 1);
  tracks[0] = std::move(track);
  auto settings = acl::get_default_compression_settings();
  settings.optimize_loops = false;
  acl::output_stats stats;
  acl::compressed_tracks *packed = nullptr;
  auto error =
      acl::compress_track_list(allocator, tracks, settings, packed, stats);
  if (error.any()) {
    if (packed)
      allocator.deallocate(packed, packed->get_size());
    return nullptr;
  }
  auto *result = acacia_acl_create(reinterpret_cast<const uint8_t *>(packed),
                                   packed->get_size());
  allocator.deallocate(packed, packed->get_size());
  return result;
}
} // namespace
extern "C" void *acacia_acl_encode(const float *values, uint32_t count,
                                   uint32_t components,
                                   float precision) noexcept {
  if (!values || !count || count > acacia_acl::max_keys || components < 1 ||
      components > 4 || !std::isfinite(precision) || precision < 0.0F)
    return nullptr;
  for (size_t index = 0; index < size_t(count) * 4; ++index)
    if (!std::isfinite(values[index]))
      return nullptr;
#if defined(__cpp_exceptions)
  try {
#endif
    switch (components) {
    case 1:
      return encode<acl::track_type8::float1f>(values, count, precision);
    case 2:
      return encode<acl::track_type8::float2f>(values, count, precision);
    case 3:
      return encode<acl::track_type8::float3f>(values, count, precision);
    case 4:
      return encode<acl::track_type8::float4f>(values, count, precision);
    default:
      return nullptr;
    }
#if defined(__cpp_exceptions)
  } catch (...) {
    return nullptr;
  }
#endif
}
#endif
