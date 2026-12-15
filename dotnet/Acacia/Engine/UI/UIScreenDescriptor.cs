namespace Acacia.Engine.UI;

/// <summary>
/// Configuration for pushing or replacing a screen on <see cref="UIScreenStack"/>.
/// </summary>
public sealed class UIScreenDescriptor
{
    public UIScreenDescriptor(EntityRef canvas)
    {
        Canvas = canvas;
    }

    public EntityRef Canvas { get; set; }
    public bool Modal { get; set; } = true;
    public bool CancelPops { get; set; } = true;
    public string? ContextMap { get; set; }
    public int Priority { get; set; }
    public string? Name { get; set; }
    public bool ManageVisibility { get; set; }
}
