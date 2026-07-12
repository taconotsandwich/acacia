//! The graph type system: the implicit-conversion lattice (spec §4.3) and the
//! polymorphic unification used by math nodes (spec §5.1, "T unifies to the
//! widest vector type among the inputs").

use crate::graph_compiler::ir::PortType;

/// Normalize `Color` to `Vec4` for arithmetic/lattice purposes (they share the
/// same WGSL representation, `vec4<f32>`).
///
/// Color-space convention: values in a graph are **linear**, consistent with the
/// rest of the pipeline — sampled textures are already GPU-linearized (their
/// `Rgba8UnormSrgb`-family formats decode sRGB on read) and lighting runs in
/// linear space. We therefore do *not* auto-insert sRGB↔linear conversions at
/// `Color` boundaries: that would double-convert already-linear texture colors
/// and silently change every existing graph. Authors that hold sRGB values
/// (e.g. from a colour picker) convert explicitly with the `ColorSpaceConversion`
/// node (`srgb_to_linear` / `linear_to_srgb`), which is the supported, flexible
/// way to cross color spaces at a chosen point.
fn norm(t: PortType) -> PortType {
    if t == PortType::Color {
        PortType::Vec4
    } else {
        t
    }
}

/// Unify two input types to the common type a polymorphic node operates on.
/// Returns `None` if the inputs are incompatible (e.g. `Vec2` and `Vec3`).
pub fn unify(a: PortType, b: PortType) -> Option<PortType> {
    use PortType::*;
    let (a, b) = (norm(a), norm(b));
    if a == b {
        return Some(a);
    }
    match (a, b) {
        // scalar widened to the vector it is combined with (splat).
        (Float, Vec2 | Vec3 | Vec4) => Some(b),
        (Vec2 | Vec3 | Vec4, Float) => Some(a),
        // integer scalars combine with floats as floats.
        (Int | UInt, Float) | (Float, Int | UInt) => Some(Float),
        _ => None,
    }
}

/// Wrap `expr` (a value of type `from`) so it reads as type `to`, per the
/// implicit-conversion lattice. Returns the new expression and whether the
/// conversion is lossy (and should emit a warning). `None` => no legal
/// conversion exists.
pub fn coerce_expr(expr: &str, from: PortType, to: PortType) -> Option<(String, bool)> {
    use PortType::*;
    let (f, t) = (norm(from), norm(to));
    if f == t {
        return Some((expr.to_string(), false));
    }
    let result = match (f, t) {
        (Float, Vec2) => (format!("vec2<f32>({expr})"), false),
        (Float, Vec3) => (format!("vec3<f32>({expr})"), false),
        (Float, Vec4) => (format!("vec4<f32>({expr})"), false),
        (Vec4, Vec3) => (format!("({expr}).xyz"), false),
        (Vec3, Vec2) => (format!("({expr}).xy"), false),
        (Vec4, Vec2) => (format!("({expr}).xy"), false),
        (Vec3, Vec4) => (format!("vec4<f32>({expr}, 1.0)"), false),
        // narrowing to scalar: extract .x, lossy.
        (Vec2 | Vec3 | Vec4, Float) => (format!("({expr}).x"), true),
        (Int | UInt, Float) => (format!("f32({expr})"), false),
        (Float, Int) => (format!("i32({expr})"), true),
        _ => return None,
    };
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PortType::*;

    #[test]
    fn unifies_scalar_with_vector() {
        assert_eq!(unify(Float, Vec3), Some(Vec3));
        assert_eq!(unify(Vec3, Float), Some(Vec3));
        assert_eq!(unify(Vec4, Color), Some(Vec4));
    }

    #[test]
    fn rejects_incompatible_vectors() {
        assert_eq!(unify(Vec2, Vec3), None);
    }

    #[test]
    fn splats_float_to_vec3() {
        let (e, warn) = coerce_expr("x", Float, Vec3).unwrap();
        assert_eq!(e, "vec3<f32>(x)");
        assert!(!warn);
    }

    #[test]
    fn truncates_vec4_to_vec3() {
        let (e, warn) = coerce_expr("c", Vec4, Vec3).unwrap();
        assert_eq!(e, "(c).xyz");
        assert!(!warn);
    }

    #[test]
    fn narrowing_to_scalar_warns() {
        let (_e, warn) = coerce_expr("v", Vec3, Float).unwrap();
        assert!(warn);
    }

    #[test]
    fn no_matrix_vector_conversion() {
        assert!(coerce_expr("m", Mat3, Vec3).is_none());
    }
}
