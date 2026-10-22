#include <math.h>
#include <cstdlib>

// The upstream sparse-row comparator reports only greater-than. Use a stable
// insertion order rather than depending on a platform qsort's interpretation.
static void acacia_xatlas_sort(void *base, size_t count, size_t size,
    int (*compare)(const void *, const void *))
{
    auto *bytes = static_cast<unsigned char *>(base);
    for (size_t i = 1; i < count; ++i) {
        for (size_t j = i; j > 0; --j) {
            auto *left = bytes + (j - 1) * size;
            auto *right = bytes + j * size;
            if (compare(left, right) <= 0)
                break;
            for (size_t k = 0; k < size; ++k) {
                const auto value = left[k];
                left[k] = right[k];
                right[k] = value;
            }
        }
    }
}

extern "C" {
float acacia_xatlas_sqrtf(float);
double acacia_xatlas_sqrt(double);
float acacia_xatlas_acosf(float);
float acacia_xatlas_atan2f(float, float);
float acacia_xatlas_sinf(float);
float acacia_xatlas_cosf(float);
float acacia_xatlas_ceilf(float);
float acacia_xatlas_floorf(float);
}

// The platform C library may round transcendental functions differently.
#define sqrtf acacia_xatlas_sqrtf
#define sqrt acacia_xatlas_sqrt
#define acosf acacia_xatlas_acosf
#define atan2f acacia_xatlas_atan2f
#define sinf acacia_xatlas_sinf
#define cosf acacia_xatlas_cosf
#define ceilf acacia_xatlas_ceilf
#define floorf acacia_xatlas_floorf
#define qsort acacia_xatlas_sort
#include "xatlas.cpp"
