using Acacia.Editor.World;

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
    /// Whether the drawer draws its field while several selected nodes share
    /// it, writing each value to all of them. Without it the field shows its
    /// default row, read-only, while several nodes are selected.
    /// </summary>
    public virtual bool SupportsMultiEdit => false;

    /// <summary>
    /// Build the field's GUI on <paramref name="gui"/>. A GUI that loads no
    /// document leaves the field its default row.
    /// </summary>
    public virtual void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
    }
}
