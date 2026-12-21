namespace Acacia.Engine.UI;

/// <summary>A DOM element's bounding rectangle in logical window coordinates.</summary>
public readonly record struct DomRect(float X, float Y, float Width, float Height)
{
    /// <summary>Top edge (<see cref="Y"/>).</summary>
    public float Top => Y;

    /// <summary>Right edge (<see cref="X"/> + <see cref="Width"/>).</summary>
    public float Right => X + Width;

    /// <summary>Bottom edge (<see cref="Y"/> + <see cref="Height"/>).</summary>
    public float Bottom => Y + Height;

    /// <summary>Left edge (<see cref="X"/>).</summary>
    public float Left => X;
}
