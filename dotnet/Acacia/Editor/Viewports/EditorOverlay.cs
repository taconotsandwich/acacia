using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Base class for editor viewport overlays. Each open viewport creates one
/// instance of every declared overlay and destroys it when the viewport closes
/// or the editor code unloads.
/// </summary>
public abstract class EditorOverlay
{
    /// <summary>The viewport this instance belongs to.</summary>
    public Viewport Viewport { get; private set; } = null!;

    /// <summary>
    /// Whether the overlay shows now. The viewport reads it again when the
    /// selection or the play state changes and after an editor command runs.
    /// </summary>
    protected virtual bool Visible => true;

    /// <summary>Runs once, when <paramref name="viewport"/> creates this instance.</summary>
    protected virtual void OnCreated(Viewport viewport)
    {
    }

    /// <summary>
    /// Runs once, after <see cref="OnCreated"/>, to build what the overlay's
    /// panel in the viewport shows. The document <paramref name="gui"/> loads
    /// is drawn inside the panel and takes the pointer only there.
    /// </summary>
    protected virtual void CreatePanelContent(EditorGui gui)
    {
    }

    /// <summary>Runs once, before the viewport drops this instance.</summary>
    protected virtual void OnWillBeDestroyed()
    {
    }

    internal bool IsVisible => Visible;

    internal void Create(Viewport viewport)
    {
        Viewport = viewport;
        OnCreated(viewport);
    }

    internal void BuildPanelContent(EditorGui gui) => CreatePanelContent(gui);

    internal void Destroy() => OnWillBeDestroyed();
}
