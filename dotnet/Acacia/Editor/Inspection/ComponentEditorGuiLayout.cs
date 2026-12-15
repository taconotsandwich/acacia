using Acacia.Editor.World;
using Acacia.Engine.UI;

namespace Acacia.Editor.Inspection;

/// <summary>
/// What a section shows: the document its GUI loaded, where the default rows
/// go (<c>before</c> or <c>after</c> the document, or null when left out or
/// for a drawn field), and which build of the GUI it is.
/// </summary>
internal sealed record ComponentEditorGuiLayout(string Id, string? Document, string? DefaultFields, ulong Instance)
{
    public const string BeforeDocument = "before";
    public const string AfterDocument = "after";
}
