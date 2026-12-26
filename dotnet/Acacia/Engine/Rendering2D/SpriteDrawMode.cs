namespace Acacia.Engine.Rendering2D;

/// <summary>How a <see cref="SpriteRenderer"/> maps its sprite texture across world space.</summary>
public enum SpriteDrawMode : byte
{
    /// <summary>
    /// Draw the sprite at its natural size (<c>rect.size / pixelsPerUnit</c>), using the sprite's
    /// polygon mesh when one is present.
    /// </summary>
    Simple = 0,

    /// <summary>
    /// 9-slice the sprite across <see cref="SpriteRenderer.Size"/>, preserving border thickness
    /// and stretching the interior.
    /// </summary>
    Sliced = 1,

    /// <summary>
    /// Tile the sprite across <see cref="SpriteRenderer.Size"/>, preserving non-zero 9-slice
    /// borders and repeating edge and interior tiles with cropped UVs.
    /// </summary>
    Tiled = 2,
}
