namespace Acacia.Engine.Rendering2D;

/// <summary>Validation failure kind reported when configuring a <see cref="SpriteMask"/>.</summary>
public enum SpriteMaskError : byte
{
    /// <summary><see cref="SpriteMask.AlphaCutoff"/> is non-finite or outside <c>0.0..=1.0</c>.</summary>
    AlphaCutoffOutOfRange = 0,
}
