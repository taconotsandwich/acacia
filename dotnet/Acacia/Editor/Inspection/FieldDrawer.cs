namespace Acacia.Editor.Inspection;

/// <summary>
/// Draws the fields that carry one inspector attribute: the GUI it builds
/// shows in place of the field's default row. A field that carries several
/// attributes with drawers is drawn by the first one written. Each drawn
/// field gets its own drawer, created when the Inspector shows the field.
/// </summary>
public abstract class FieldDrawer
{
    /// <summary>
    /// Build the field's GUI on <paramref name="gui"/>. A GUI that loads no
    /// document leaves the field its default row.
    /// </summary>
    protected virtual void CreateGui(EditorGui gui, FieldHandle field) { }

    internal void BuildGui(EditorGui gui, FieldHandle field) => CreateGui(gui, field);
}
