#define ACACIA_ACL_AUTHORING
#include "bridge.cpp"
#include <cassert>
#include <iostream>
#include <vector>
void rehash(std::vector<uint8_t> &bytes) {
  const auto hash = acl::hash32(bytes.data() + 8, bytes.size() - 8);
  std::memcpy(bytes.data() + 4, &hash, 4);
}
void mutate(std::vector<uint8_t> &bytes, size_t offset, uint32_t value) {
  std::memcpy(bytes.data() + offset, &value, 4);
  rehash(bytes);
}
int main() {
  assert(!acacia_acl_create(nullptr, 0));
  assert(!acacia_acl_key(nullptr, 0, nullptr));
  uint64_t tested = 0;
  for (uint32_t components = 1; components <= 4; ++components)
    for (uint32_t count : {1u, 2u, 16u, 301u})
      for (float precision : {0.0F, 0.001F}) {
        std::vector<float> values(count * 4);
        for (uint32_t i = 0; i < count; ++i)
          for (uint32_t j = 0; j < components; ++j)
            values[i * 4 + j] = std::sin(float(i) * 0.01F + float(j));
        void *handle =
            acacia_acl_encode(values.data(), count, components, precision);
        if (!handle) {
          std::cerr << "encoding failed " << components << " " << count << " "
                    << precision << std::endl;
          return 1;
        }
        const auto *data = acacia_acl_data(handle);
        size_t size = acacia_acl_size(handle);
        std::vector<uint8_t> bytes(data, data + size);
        float decoded[4] = {};
        for (uint32_t i = 0; i < count; ++i) {
          assert(acacia_acl_key(handle, i, decoded));
          for (uint32_t j = 0; j < components; ++j)
            assert(std::abs(decoded[j] - values[i * 4 + j]) <=
                   precision + 0.000001F);
        }
        assert(!acacia_acl_key(handle, count, decoded));
        assert(!acacia_acl_key(handle, UINT32_MAX, decoded));
        assert(!acacia_acl_key(handle, 0, nullptr));
        acacia_acl_destroy(handle);
        for (size_t length = 0; length < size; ++length) {
          assert(!acacia_acl_create(bytes.data(), length));
          ++tested;
        }
        for (size_t offset : {size_t(0), size_t(8), size_t(12), size_t(16),
                              size_t(20), size_t(24), size_t(28), size_t(32),
                              size_t(36), size_t(40), size_t(44), size_t(48)}) {
          for (uint32_t value :
               {0u, 0xffffffffu, 0x80000000u, 0x7fffffffu, 1u, 65536u}) {
            auto bad = bytes;
            mutate(bad, offset, value);
            void *candidate = acacia_acl_create(bad.data(), bad.size());
            if (candidate)
              acacia_acl_destroy(candidate);
            ++tested;
          }
        }
        for (size_t field : {size_t(36), size_t(40), size_t(44), size_t(48)}) {
          auto bad = bytes;
          mutate(bad, field, uint32_t((bytes.size() + 4099) & ~3u));
          assert(!acacia_acl_create(bad.data(), bad.size()));
          ++tested;
        }
        for (uint32_t rate = 25; rate <= 255; ++rate) {
          auto bad = bytes;
          bad[52] = uint8_t(rate);
          rehash(bad);
          assert(!acacia_acl_create(bad.data(), bad.size()));
          ++tested;
        }
        uint32_t random = 0x182349ba;
        for (size_t iteration = 0; iteration < 1000; ++iteration) {
          auto bad = bytes;
          random = random * 1664525u + 1013904223u;
          size_t offset = random % bad.size();
          bad[offset] ^= uint8_t(1u << (random % 8));
          rehash(bad);
          void *candidate = acacia_acl_create(bad.data(), bad.size());
          if (candidate)
            acacia_acl_destroy(candidate);
          ++tested;
        }
      }
  std::cout << "checked cases=" << tested
            << " all bounded decode and ownership checks passed" << std::endl;
}
