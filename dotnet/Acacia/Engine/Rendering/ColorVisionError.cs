#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a <see cref="ColorVision"/> option was refused.</summary>
public enum ColorVisionError : byte
{
    /// <summary>The strength is not from 0 to 1.</summary>
    InvalidStrength = 0,
}
