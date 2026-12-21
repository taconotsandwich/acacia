namespace Acacia.Editor.Graphs;

internal sealed record GraphLiveAdapterEntry(string Domain, Func<GraphLiveAdapter> Create);
