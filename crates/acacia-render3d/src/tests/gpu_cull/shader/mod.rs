/// Build the cull shader by inlining its `#import`s. acacia-render does not
/// depend on the shader preprocessor crate, so a minimal resolver handles the
/// `#ifdef <NAME>` / `#else` / `#endif` / `#import` directives directly.
///
/// Two guard names are recognised: `HAS_HIZ` (the occlusion test) and
/// `MULTI_BATCH` (the per-batch indirect-args array for the multi-draw path).
/// A guard is "defined" when the matching argument is set; defined branches
/// keep their body (only the directive lines drop) and undefined branches drop
/// their body. `#else` flips the active branch. The directives never nest in
/// this shader, but the stack-based resolver handles nesting correctly anyway.
///
/// When `has_hiz` is true the `hiz_test.wgsl` helpers are inlined alongside
/// `instance.wgsl`; when false those imports and their guarded callers drop,
/// yielding the frustum-only variant.
///
/// `multi_batch` selects the `array<DrawIndexedIndirectArgs>` binding + the
/// per-batch routing in `cs_main`; the single-batch (`multi_batch = false`)
/// output is byte-identical to what the #4 path compiled, so existing callers
/// (and their tests) are unaffected.
pub(super) fn cull_shader_source_with(has_hiz: bool, multi_batch: bool) -> String {
    cull_shader_source_guards(has_hiz, multi_batch, CullPhase::Single)
}

/// WGSL for the two-phase occlusion cull, phase 1 (entry point `cs_phase1`).
///
/// Compiled from the same `shaders/cull/gpu_cull.wgsl` source as the
/// single-phase path with the `TWO_PHASE` guard defined (which also forces the
/// HiZ helpers in). Bindings, in order: `params` (uniform 0), `instances`
/// (storage read 1), `visible_indices` (storage read_write 2),
/// `rejected_indices` (storage read_write 3), `hiz_pyramid` (storage read 4) --
/// four storage buffers, within the downlevel limit. Both list buffers pack
/// their count in element `[0]` with indices from `[1]`.
pub fn two_phase_cull_phase1_source() -> String {
    cull_shader_source_guards(true, false, CullPhase::Phase1)
}

/// WGSL for the two-phase occlusion cull, phase 2 (entry point `cs_phase2`).
///
/// Defines the `PHASE2` guard. Bindings, in order: `params` (uniform 0),
/// `instances` (storage read 1), `rejected_indices` (storage read 2 -- the
/// input list produced by phase 1), `visible_indices` (storage read_write 3),
/// `hiz_pyramid` (storage read 4) -- four storage buffers. Frustum is already
/// known to pass for every rejected entry, so phase 2 applies only the HiZ test
/// (against the rebuilt pyramid) and appends recoveries to `visible_indices`.
pub fn two_phase_cull_phase2_source() -> String {
    cull_shader_source_guards(true, false, CullPhase::Phase2)
}

/// Which cull entry point / binding layout the shader is compiled for. The
/// default (`Single`) is the #3-#5 single-phase path; the two phases are the
/// opt-in two-phase occlusion variants (#14). The phase selects exactly one of
/// the mutually-exclusive `#ifdef TWO_PHASE` / `#ifdef PHASE2` shader blocks; a
/// `Single` build defines neither guard, so the single-phase bindings and
/// `cs_main` emit byte-for-byte as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CullPhase {
    /// Single-phase cull (`cs_main`): the existing #3-#5 path.
    Single,
    /// Two-phase, phase 1 (`cs_phase1`): survivors -> visible, HiZ-only
    /// rejections -> rejected list. Always implies the HiZ test.
    Phase1,
    /// Two-phase, phase 2 (`cs_phase2`): re-test the rejected list against the
    /// fresh pyramid, appending recoveries to visible. Always implies HiZ.
    Phase2,
}

/// Core `#ifdef` resolver. `has_hiz` / `multi_batch` keep their #3-#5 meaning;
/// `phase` additionally defines `TWO_PHASE` or `PHASE2` for the two-phase
/// variants. The two-phase entry points always perform the HiZ test, so a
/// `Phase1`/`Phase2` build forces `HAS_HIZ` on (inlining `hiz_test.wgsl` and
/// keeping `sample_hiz` / `hiz_cull`). When `phase` is `Single` neither
/// two-phase guard is defined, so the resolver reproduces the single-phase
/// output exactly -- existing callers and their golden tests are unaffected.
pub(super) fn cull_shader_source_guards(has_hiz: bool, multi_batch: bool, phase: CullPhase) -> String {
    let two_phase = phase == CullPhase::Phase1;
    let phase2 = phase == CullPhase::Phase2;
    // Both two-phase entry points sample the HiZ pyramid, so the helpers must
    // be inlined regardless of the caller's `has_hiz` request.
    let has_hiz = has_hiz || two_phase || phase2;

    let instance = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl"));
    let cull = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/gpu_cull.wgsl"));

    let mut out = String::new();
    out.push_str(instance);
    out.push('\n');
    if has_hiz {
        out.push_str(include_str!(concat!(env!("OUT_DIR"), "/shaders/common/hiz.wgsl")));
        out.push('\n');
        out.push_str(include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/hiz_test.wgsl")));
        out.push('\n');
    }

    let is_defined = |name: &str| match name {
        "HAS_HIZ" => has_hiz,
        "MULTI_BATCH" => multi_batch,
        "TWO_PHASE" => two_phase,
        "PHASE2" => phase2,
        // Unknown guards are treated as undefined so their bodies drop, which
        // keeps an unrecognised `#ifdef` from leaking unguarded code.
        _ => false,
    };

    // Per-level state: `emit` is whether the current branch's body should be
    // kept. A level becomes inactive (body dropped) if any enclosing level is
    // inactive, regardless of the guard.
    let mut stack: Vec<bool> = Vec::new();
    let emitting = |stack: &[bool]| stack.iter().all(|&e| e);

    for line in cull.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("#ifdef") {
            let name = rest.trim();
            stack.push(is_defined(name));
            continue;
        }
        if trimmed == "#else" {
            if let Some(top) = stack.last_mut() {
                *top = !*top;
            }
            continue;
        }
        if trimmed == "#endif" {
            stack.pop();
            continue;
        }
        if !emitting(&stack) || trimmed.starts_with("#import") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}
