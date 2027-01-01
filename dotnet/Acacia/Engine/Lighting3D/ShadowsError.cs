#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>The rule a refused <see cref="Shadows"/> option broke.</summary>
public enum ShadowsError : byte
{
    /// <summary>The atlas size is below 1.</summary>
    InvalidAtlasSize = 0,

    /// <summary>The cascade count is outside 1 to 4.</summary>
    InvalidCascadeCount = 1,
}
