namespace Acacia.Editor.Graphs;

internal sealed record GraphNodePreviewProviderEntry(string Domain, Func<GraphNodePreviewProvider> Create);
