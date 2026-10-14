#pragma once
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
namespace acacia_acl {
constexpr uint32_t max_keys = 1048576;
constexpr size_t max_bytes = size_t(max_keys) * 16 + 128;
template <class T> T read(const uint8_t *bytes, size_t offset) noexcept {
  T value;
  std::memcpy(&value, bytes + offset, sizeof(value));
  return value;
}
inline bool validate(const uint8_t *bytes, size_t length) noexcept {
  if (!bytes || length < 71 || length > max_bytes)
    return false;
  if (read<uint32_t>(bytes, 0) != length ||
      read<uint32_t>(bytes, 8) != 0xac11ac11 ||
      read<uint16_t>(bytes, 12) != 10 || bytes[14] != 0 || bytes[15] > 3 ||
      read<uint32_t>(bytes, 16) != 1 || read<float>(bytes, 24) != 1.0F ||
      read<uint32_t>(bytes, 28) != 0 || read<uint32_t>(bytes, 36) != 20)
    return false;
  const uint32_t count = read<uint32_t>(bytes, 20);
  if (count == 0 || count > max_keys)
    return false;
  const uint32_t components = bytes[15] + 1;
  const uint32_t rate = bytes[52];
  if (rate > 24)
    return false;
  const uint32_t bits = rate == 24 ? 32 : rate;
  if (read<uint32_t>(bytes, 32) != bits * components)
    return false;
  const size_t constant_bytes = bits == 0 ? components * 4 : 0;
  const size_t range_bytes = bits > 0 && bits < 32 ? components * 8 : 0;
  const size_t animated_bytes = (size_t(count) * bits * components + 7) / 8;
  const size_t constant_offset = 56;
  const size_t range_offset = constant_offset + constant_bytes;
  const size_t animated_offset = range_offset + range_bytes;
  if (read<uint32_t>(bytes, 40) != constant_offset - 32 ||
      read<uint32_t>(bytes, 44) != range_offset - 32 ||
      read<uint32_t>(bytes, 48) != animated_offset - 32 ||
      length != animated_offset + animated_bytes + 15)
    return false;
  for (size_t offset = constant_offset; offset < animated_offset; offset += 4)
    if (!std::isfinite(read<float>(bytes, offset)))
      return false;
  return true;
}
} // namespace acacia_acl
