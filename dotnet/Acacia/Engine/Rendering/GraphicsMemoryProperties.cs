#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
internal enum GraphicsMemoryProperties : ushort
{
    None = 0,
    DeviceLocal = 1 << 0,
    HostVisible = 1 << 1,
    HostCoherent = 1 << 2,
    HostCached = 1 << 3,
    LazilyAllocated = 1 << 4,
}
