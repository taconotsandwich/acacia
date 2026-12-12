using Acacia.Editor.World;

namespace Acacia.Editor.Inspection;

/// <summary>
/// The GUI a <see cref="ComponentEditor{T}"/> builds for its component's
/// section of the Inspector. A loaded document shows in place of the
/// section's default rows, which <see cref="AddDefaultFields"/> brings back
/// where it is called: before the document when called before
/// <see cref="EditorGui.Load"/>, after it otherwise. A GUI that loads no
/// document shows the default rows alone.
/// </summary>
public sealed class InspectorGui : EditorGui
{
    internal InspectorGui(IReadOnlyList<NodeRef> nodes)
        : base(EditorApplication.RepaintAll)
    {
        Node = nodes[0];
        Nodes = nodes;
    }

    /// <summary>The primary node whose component the section shows, first in <see cref="Nodes"/>.</summary>
    public NodeRef Node { get; }

    /// <summary>Every node whose component the section shows, in selection order.</summary>
    public IReadOnlyList<NodeRef> Nodes { get; }

    /// <summary>Where the default rows go, or null when they are left out.</summary>
    internal InspectorDefaultFields? DefaultFields { get; private set; }

    /// <summary>Shows the section's default rows here, before or after the document.</summary>
    /// <exception cref="InvalidOperationException">The default rows were already added.</exception>
    public void AddDefaultFields()
    {
        if (DefaultFields is not null)
        {
            throw new InvalidOperationException("The default fields were already added to this inspector GUI.");
        }

        DefaultFields = DocumentPath is null
            ? InspectorDefaultFields.BeforeDocument
            : InspectorDefaultFields.AfterDocument;
    }
}

/// <summary>Where an <see cref="InspectorGui"/> puts its section's default rows.</summary>
internal enum InspectorDefaultFields
{
    BeforeDocument,
    AfterDocument,
}
