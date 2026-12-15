#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Filter mode codes matching Rust TextureFilterMode.</summary>
public enum TextureFilterMode : byte
{
    Point = 0,
    Bilinear = 1,
    Trilinear = 2,
}
