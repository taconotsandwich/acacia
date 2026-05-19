namespace Acacia.Engine;

/// <summary>Renders a 2D sprite in the scene.</summary>
internal sealed class SpriteRenderer : Renderer
{
    internal SpriteRenderer(EntityRef entity) : base(entity) { }

    /// <summary>Horizontal flip.</summary>
    public bool FlipX { get; set; }

    /// <summary>Vertical flip.</summary>
    public bool FlipY { get; set; }

    /// <summary>Sorting order within the same layer.</summary>
    public int SortingOrder { get; set; }
}
