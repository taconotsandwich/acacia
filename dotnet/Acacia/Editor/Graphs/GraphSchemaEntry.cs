namespace Acacia.Editor.Graphs;

internal sealed record GraphSchemaEntry(string Domain, Func<GraphSchemaProvider> Create);
