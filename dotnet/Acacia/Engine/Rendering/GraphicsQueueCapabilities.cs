#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
internal enum GraphicsQueueCapabilities : byte
{
    None = 0,
    Graphics = 1 << 0,
    Compute = 1 << 1,
    Transfer = 1 << 2,
    Present = 1 << 3,
}
