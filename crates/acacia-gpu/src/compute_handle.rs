/// One kernel of a compute shader: an entry point, named when a script asks
/// the shader for it and used for every dispatch of it.
///
/// It belongs to the shader that gave it and stays good while that shader
/// lives, also when the shader's asset is edited and loaded again. A kernel
/// that the edited shader lacks makes its dispatches fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComputeKernel {
    pub(crate) shader: u64,
    pub(crate) slot: u32,
}

/// One input of a compute shader: a field of its uniform block, a storage
/// buffer, a sampled texture or a storage texture, named when a script asks
/// the shader for it and used for every value set on it.
///
/// It belongs to the shader that gave it and stays good while that shader
/// lives, also when the shader's asset is edited and loaded again. Setting an
/// input that the edited shader lacks fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComputeInput {
    pub(crate) shader: u64,
    pub(crate) slot: u32,
}
