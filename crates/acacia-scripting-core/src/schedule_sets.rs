//! The schedule set labels the native Rust-script systems install under.
//!
//! Six sets, two per engine phase: the world-exclusive stage runner (installed by
//! the host's boot wiring in `acacia-runtime`) and the group of declared-access
//! parallel nodes (installed by `acacia-script-rs`). A set label is a plain string
//! the executor matches by value, so every crate that names one must name the same
//! bytes - which is why they live here rather than beside either installer.
//!
//! The third such crate is `acacia-scripting-ffi`: its managed lifecycle reconcile
//! orders the managed finish node of each phase before that phase's two native
//! sets, so managed and native scripts keep a fixed intra-phase order instead of
//! falling back on schedule insertion order.

/// Set of the world-exclusive native update runner (fused `Start`+`Update`).
pub const NATIVE_SCRIPTS_UPDATE_SET: &str = "acacia_native_scripts_update";

/// Set of the world-exclusive native fixed-update runner.
pub const NATIVE_SCRIPTS_FIXED_UPDATE_SET: &str = "acacia_native_scripts_fixed_update";

/// Set of the world-exclusive native late-update runner.
pub const NATIVE_SCRIPTS_LATE_UPDATE_SET: &str = "acacia_native_scripts_late_update";

/// Set of the declared-access parallel nodes of the update stage. Distinct from
/// [`NATIVE_SCRIPTS_UPDATE_SET`], so the declared nodes and the exclusive runner
/// of one phase never share a set.
pub const NATIVE_SCRIPTS_DECLARED_UPDATE_SET: &str = "acacia_native_scripts_declared_update";

/// Set of the declared-access parallel nodes of the fixed-update stage.
pub const NATIVE_SCRIPTS_DECLARED_FIXED_SET: &str = "acacia_native_scripts_declared_fixed";

/// Set of the declared-access parallel nodes of the late-update stage.
pub const NATIVE_SCRIPTS_DECLARED_LATE_SET: &str = "acacia_native_scripts_declared_late";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_labels_are_distinct() {
        let labels = [
            NATIVE_SCRIPTS_UPDATE_SET,
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            NATIVE_SCRIPTS_LATE_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_FIXED_SET,
            NATIVE_SCRIPTS_DECLARED_LATE_SET,
        ];
        for (index, label) in labels.iter().enumerate() {
            assert!(!label.is_empty(), "the empty label is the unnamed set");
            for other in &labels[index + 1..] {
                assert_ne!(label, other, "set labels must be distinct");
            }
        }
    }
}
