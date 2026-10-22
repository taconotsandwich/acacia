// Pin the implementation as well as the call order: the host libm is not an
// interchange format for imported asset bytes.
#[no_mangle]
extern "C" fn acacia_xatlas_sqrtf(value: f32) -> f32 {
    libm::sqrtf(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_sqrt(value: f64) -> f64 {
    libm::sqrt(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_acosf(value: f32) -> f32 {
    libm::acosf(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_atan2f(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}
#[no_mangle]
extern "C" fn acacia_xatlas_sinf(value: f32) -> f32 {
    libm::sinf(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_cosf(value: f32) -> f32 {
    libm::cosf(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_ceilf(value: f32) -> f32 {
    libm::ceilf(value)
}
#[no_mangle]
extern "C" fn acacia_xatlas_floorf(value: f32) -> f32 {
    libm::floorf(value)
}
