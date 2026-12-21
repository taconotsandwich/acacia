using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphEditorSnapshot
{
    public GraphSessionId? SessionId { get; init; }

    public AssetId AssetId { get; init; }

    public string SourcePath { get; init; } = string.Empty;

    public string SourceHash { get; init; } = string.Empty;

    public ulong Revision { get; init; }

    public GraphDocument Document { get; init; } = new();

    public GraphViewState View { get; init; } = new();

    public IReadOnlyList<GraphDiagnostic> Diagnostics { get; init; } = Array.Empty<GraphDiagnostic>();

    public GraphImportState ImportState { get; init; } = new GraphImportState.NotAttempted();

    public IReadOnlyList<GraphNodeCreateOption> NodeCreateOptions { get; init; } = Array.Empty<GraphNodeCreateOption>();
}
