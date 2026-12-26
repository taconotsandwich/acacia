namespace Acacia.Engine.Rendering2D;

/// <summary>Validation failure kind reported when configuring a <see cref="SpriteRenderer"/>.</summary>
public enum SpriteRendererError : byte
{
    /// <summary><see cref="SpriteRenderer.Size"/> contains a non-finite or negative component.</summary>
    InvalidSize = 0,
}
