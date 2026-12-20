namespace Acacia.Engine.UI;

/// <summary>
/// Configuration for pushing or replacing a screen on <see cref="UIScreenStack"/>.
/// </summary>
public sealed class UIScreenDescriptor
{
    public UIScreenDescriptor(Entity canvas)
    {
        Canvas = canvas;
    }

    public Entity Canvas { get; set; }
    public bool Modal { get; set; } = true;
    public bool CancelPops { get; set; } = true;
    public string? ContextMap { get; set; }
    public int Priority { get; set; }
    public string? Name { get; set; }
    public bool ManageVisibility { get; set; }
}
