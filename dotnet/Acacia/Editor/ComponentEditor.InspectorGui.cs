using Acacia.Engine;

namespace Acacia.Editor.Inspection;

public abstract partial class ComponentEditor
{
    /// <summary>
    /// Runs when the component's section of the Inspector shows, before
    /// <c>CreateInspectorGUI</c>: the Inspector came to show one node that
    /// carries the component, by a selection change, an unlock or a reload.
    /// The Inspector shows one node at a time, so OnEnable and
    /// <see cref="OnDisable"/> alternate on the type's one editor.
    /// </summary>
    protected virtual void OnEnable()
    {
    }

    /// <summary>
    /// Runs when the component's section goes away, and before the editor
    /// code unloads. An OnEnable or <c>CreateInspectorGUI</c> that throws has
    /// it run at once, as cleanup.
    /// </summary>
    protected virtual void OnDisable()
    {
    }

    internal void Enable() => OnEnable();

    internal void Disable() => OnDisable();

    internal abstract void BuildInspectorGui(InspectorGui gui);
}

public abstract partial class ComponentEditor<T>
    where T : AcaciaScript
{
    /// <summary>
    /// Builds the GUI of the component's section of the Inspector, while it shows
    /// one node. Without an override the section shows its default rows.
    /// </summary>
    protected virtual void CreateInspectorGUI(InspectorGui gui) => gui.AddDefaultFields();

    internal sealed override void BuildInspectorGui(InspectorGui gui) => CreateInspectorGUI(gui);
}
