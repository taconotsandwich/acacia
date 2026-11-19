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
namespace {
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
      : bytes(
            static_cast<uint8_t *>(::operator new(size, std::align_val_t(64)))),
        length(size) {
    std::memcpy(bytes, source, size);
  }
  ~Decoder() { ::operator delete(bytes, std::align_val_t(64)); }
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
} // namespace
extern "C" void *acacia_acl_create(const uint8_t *bytes,
                                   size_t length) noexcept {
  if (!acacia_acl::validate(bytes, length))
    return nullptr;
  try {
    auto decoder = std::make_unique<Decoder>(bytes, length);
    if (decoder->tracks().is_valid(true).any())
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
  } catch (...) {
    return nullptr;
  }
}
extern "C" void acacia_acl_destroy(void *handle) noexcept {
  delete static_cast<Decoder *>(handle);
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
namespace {
struct Allocator : acl::iallocator {
  void *allocate(size_t size, size_t alignment = 16) override {
    if (alignment > 64)
      throw std::bad_alloc();
    return ::operator new(size ? size : 1, std::align_val_t(64));
  }
  void deallocate(void *pointer, size_t) override {
    ::operator delete(pointer, std::align_val_t(64));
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
  try {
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
  } catch (...) {
    return nullptr;
  }
}
#endif
