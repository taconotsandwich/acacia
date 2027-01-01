//! Numbers the inputs of project compute shaders, whose source gives them
//! names only.

use std::collections::BTreeSet;

use crate::preprocessor::PreprocessOutput;

/// A project compute shader input that carries its own binding numbers.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "compute shader input '{name}' has @group and @binding, which the engine gives every input; \
     remove them [{file}:{line}]"
)]
pub struct AuthoredComputeBinding {
    pub name: String,
    pub file: String,
    pub line: u32,
}

/// Write `@group(0) @binding(n)` before every uniform, storage buffer and
/// texture of `output` that has no binding, when it is a compute shader, in
/// the order of the source. Lines keep their numbers, so `output`'s source
/// map still holds.
///
/// A file without an entry point, which other shaders import, is numbered
/// too, so that it can be validated on its own. A shader with only vertex and
/// fragment entry points is left alone, and so is one that does not parse,
/// whose errors validation reports.
///
/// A compute shader refuses numbers in the source, other than in the files
/// `is_engine_file` names, whose numbers its own inputs keep clear of.
pub fn number_compute_inputs(
    output: &mut PreprocessOutput,
    is_engine_file: impl Fn(&str) -> bool,
) -> Result<(), AuthoredComputeBinding> {
    let Ok(module) = naga::front::wgsl::parse_str(&output.wgsl) else {
        return Ok(());
    };
    let is_compute = module
        .entry_points
        .iter()
        .any(|entry| entry.stage == naga::ShaderStage::Compute);
    if !is_compute && !module.entry_points.is_empty() {
        return Ok(());
    }

    let mut taken = BTreeSet::new();
    let mut unnumbered = Vec::new();
    for (handle, variable) in module.global_variables.iter() {
        if !matches!(
            variable.space,
            naga::AddressSpace::Uniform | naga::AddressSpace::Storage { .. } | naga::AddressSpace::Handle
        ) {
            continue;
        }
        let Some(span) = module.global_variables.get_span(handle).to_range() else {
            continue;
        };
        let Some(binding) = variable.binding else {
            unnumbered.push(span.start);
            continue;
        };
        if binding.group == 0 {
            taken.insert(binding.binding);
        }
        let output_line = output.wgsl[..span.start].matches('\n').count() as u32 + 1;
        if is_compute
            && let Some(source) = output.source_map.lookup(output_line)
            && !is_engine_file(&source.source_file)
        {
            return Err(AuthoredComputeBinding {
                name: variable.name.clone().unwrap_or_default(),
                file: source.source_file.clone(),
                line: source.source_line,
            });
        }
    }

    unnumbered.sort_unstable();
    let mut numbered = String::with_capacity(output.wgsl.len() + unnumbered.len() * 24);
    let mut copied = 0;
    let mut free = (0u32..).filter(|binding| !taken.contains(binding));
    for (start, binding) in unnumbered.into_iter().zip(&mut free) {
        numbered.push_str(&output.wgsl[copied..start]);
        numbered.push_str(&format!("@group(0) @binding({binding}) "));
        copied = start;
    }
    numbered.push_str(&output.wgsl[copied..]);
    output.wgsl = numbered;
    Ok(())
}

#[cfg(test)]
#[path = "tests/compute_inputs.rs"]
mod tests;
