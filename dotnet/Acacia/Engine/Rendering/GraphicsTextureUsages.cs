#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
internal enum GraphicsTextureUsages : uint
{
    None = 0,
    CopySource = 1U << 0,
    CopyDestination = 1U << 1,
    TextureBinding = 1U << 2,
    StorageBinding = 1U << 3,
    RenderAttachment = 1U << 4,
}
