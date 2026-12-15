#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Wrap mode codes matching Rust TextureWrapMode.</summary>
public enum TextureWrapMode : byte
{
    Repeat = 0,
    Clamp = 1,
    Mirror = 2,
}
