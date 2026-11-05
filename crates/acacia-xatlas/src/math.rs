// Pin the implementation as well as the call order: the host libm is not an
// interchange format for imported asset bytes.
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_sqrtf(value: f32) -> f32 {
    libm::sqrtf(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_sqrt(value: f64) -> f64 {
    libm::sqrt(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_acosf(value: f32) -> f32 {
    libm::acosf(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_atan2f(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_sinf(value: f32) -> f32 {
    libm::sinf(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_cosf(value: f32) -> f32 {
    libm::cosf(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_ceilf(value: f32) -> f32 {
    libm::ceilf(value)
}
#[unsafe(no_mangle)]
extern "C" fn acacia_xatlas_floorf(value: f32) -> f32 {
    libm::floorf(value)
}
