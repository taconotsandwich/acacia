#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
internal enum GraphicsTextureFormatFeatures : ushort
{
    None = 0,
    Filterable = 1 << 0,
    Blendable = 1 << 1,
    MultisampleX2 = 1 << 2,
    MultisampleX4 = 1 << 3,
    MultisampleX8 = 1 << 4,
    MultisampleX16 = 1 << 5,
    MultisampleResolve = 1 << 6,
    StorageReadOnly = 1 << 7,
    StorageWriteOnly = 1 << 8,
    StorageReadWrite = 1 << 9,
    Compressed = 1 << 10,
    StorageAtomic = 1 << 11,
}
