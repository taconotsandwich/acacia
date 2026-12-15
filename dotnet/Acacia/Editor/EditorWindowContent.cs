using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>The document an open editor window presents, and the number of repaints it requested.</summary>
internal sealed record EditorWindowContent(string DeclarationId, string? Document, ulong Repaints, ulong Instance);
