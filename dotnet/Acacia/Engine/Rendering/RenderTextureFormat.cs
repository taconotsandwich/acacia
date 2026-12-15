#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Render texture format codes matching Rust RenderTextureFormat.</summary>
public enum RenderTextureFormat : byte
{
    /// Bgra8Unorm -- matches swapchain format.
    Default = 0,

    /// HDR rendering.
    Rgba16Float = 1,

    /// Depth-only / shadow maps.
    R32Float = 2,

    /// Full-precision HDR rendering.
    Rgba32Float = 3,

    /// Packed HDR rendering.
    Rg11B10Ufloat = 4,
}
