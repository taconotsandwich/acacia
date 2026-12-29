namespace Acacia.Editor.Inspection;

public abstract partial class ComponentEditor
{
    /// <summary>
    /// Runs when the component's section of the Inspector shows, before
    /// <see cref="CreateInspectorGui(InspectorGui)"/>: the Inspector came to
    /// show nodes that carry the component, by a selection change, an unlock or
    /// a reload. Another set of nodes shows the section again. The Inspector
    /// shows one section per component type, so OnEnable and
    /// <see cref="OnDisable"/> alternate on the type's one editor.
    /// </summary>
    protected virtual void OnEnable() { }

    /// <summary>
    /// Runs when the component's section goes away, and before the editor
    /// code unloads. An OnEnable or <see cref="CreateInspectorGui(InspectorGui)"/>
    /// that throws has it run at once, as cleanup.
    /// </summary>
    protected virtual void OnDisable() { }

    /// <summary>
    /// Builds the GUI of the component's section of the Inspector, while it shows
    /// one node, or several for an editor that supports multi-edit. Without an
    /// override the section shows its default rows.
    /// </summary>
    protected virtual void CreateInspectorGui(InspectorGui gui) => gui.AddDefaultFields();

    internal void Enable() => OnEnable();

    internal void Disable() => OnDisable();

    internal void BuildInspectorGui(InspectorGui gui) => CreateInspectorGui(gui);
}
