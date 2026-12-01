use acacia_rhi::BufferUsages;

#[derive(Debug, Clone, Copy)]
pub struct BufferInitDescriptor<'a> {
    pub label: Option<&'a str>,
    pub contents: &'a [u8],
    pub usage: BufferUsages,
}
