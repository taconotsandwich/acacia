#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Why a <see cref="MaterialOverrides"/> call was refused.</summary>
public enum MaterialOverrideError : byte
{
    /// <summary>The node has no renderer that draws a material.</summary>
    MissingRenderer = 0,

    /// <summary>The node has more than one renderer that draws a material.</summary>
    SeveralRenderers = 1,

    /// <summary>The world has no material layouts to check against.</summary>
    MissingMaterialLayouts = 2,

    /// <summary>The material has no property with the key.</summary>
    UnknownProperty = 3,

    /// <summary>The property takes a value of another kind.</summary>
    PropertyKindMismatch = 4,

    /// <summary>Two property names of the material share the key.</summary>
    PropertyKeyCollision = 5,

    /// <summary>A component of the value is not finite.</summary>
    NotFinite = 6,

    /// <summary>The texture reference is empty.</summary>
    NilTexture = 7,

    /// <summary>The set holds the most entries it takes.</summary>
    TooManyOverrides = 8,
}
