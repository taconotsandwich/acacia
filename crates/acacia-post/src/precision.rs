//! Half-precision (`f16`) variant selection for post-processing compute
//! kernels.
//!
//! The HDR post kernels (SSAO, SSR, bloom) are single-sourced and parametrised
//! over a half-type alias `hf`. Precision-tolerant intermediate ALU is written
//! in terms of `hf` (and the `hf2`/`hf3`/`hf4` vector aliases); texture I/O,
//! storage formats, and bind-group layouts stay `f32` and are unchanged. At
//! pipeline-build time the kernel source is prefixed with one of two preludes:
//!
//! * the **f16 prelude** (`enable f16; alias hf = f16; ...`) when the adapter
//!   advertises [`wgpu::Features::SHADER_F16`], so the `hf` math runs in half
//!   precision; or
//! * the **f32 prelude** (`alias hf = f32; ...`) otherwise, which makes every
//!   `hf` conversion an identity and reproduces the original f32 kernel
//!   bit-for-bit.
//!
//! Selection is keyed off [`acacia_gpu::GpuDevice::supports_f16`].

/// Prelude prepended to a half-typed kernel to run its `hf` math in `f16`.
pub const F16_PRELUDE: &str = "enable f16;\n\
alias hf = f16;\n\
alias hf2 = vec2<f16>;\n\
alias hf3 = vec3<f16>;\n\
alias hf4 = vec4<f16>;\n";

/// Prelude prepended to a half-typed kernel to run its `hf` math in `f32`.
/// Makes every `hf(...)` an identity conversion, so the kernel is identical to
/// the original full-precision version.
pub const F32_PRELUDE: &str = "alias hf = f32;\n\
alias hf2 = vec2<f32>;\n\
alias hf3 = vec3<f32>;\n\
alias hf4 = vec4<f32>;\n";

/// Returns `source` prefixed with the `f16` or `f32` prelude depending on
/// `supports_f16`. The kernel body is shared; only the `hf` alias differs.
pub fn with_precision_prelude(source: &str, supports_f16: bool) -> String {
    let prelude = if supports_f16 {
        F16_PRELUDE
    } else {
        F32_PRELUDE
    };
    let mut out = String::with_capacity(prelude.len() + source.len());
    out.push_str(prelude);
    out.push_str(source);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_prelude_enables_f16_and_aliases_half() {
        assert!(F16_PRELUDE.contains("enable f16;"));
        assert!(F16_PRELUDE.contains("alias hf = f16;"));
        assert!(F16_PRELUDE.contains("alias hf3 = vec3<f16>;"));
    }

    #[test]
    fn f32_prelude_aliases_full_precision_without_enable() {
        assert!(!F32_PRELUDE.contains("enable f16;"));
        assert!(F32_PRELUDE.contains("alias hf = f32;"));
        assert!(F32_PRELUDE.contains("alias hf3 = vec3<f32>;"));
    }

    #[test]
    fn prelude_is_prepended_to_source() {
        let body = "fn cs_main() {}\n";
        let f16 = with_precision_prelude(body, true);
        let f32 = with_precision_prelude(body, false);
        assert!(f16.starts_with(F16_PRELUDE));
        assert!(f16.ends_with(body));
        assert!(f32.starts_with(F32_PRELUDE));
        assert!(f32.ends_with(body));
    }
}
