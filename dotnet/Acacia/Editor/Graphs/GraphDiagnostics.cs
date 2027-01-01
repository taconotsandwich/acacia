using System.Collections;

namespace Acacia.Editor.Graphs;

/// <summary>The problems a schema provider found in a graph, in the order it added them.</summary>
public sealed class GraphDiagnostics : IReadOnlyList<GraphDiagnostic>
{
    private readonly List<GraphDiagnostic> _items = new();

    public int Count => _items.Count;

    public GraphDiagnostic this[int index] => _items[index];

    public bool HasErrors => _items.Any(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

    public void Add(GraphDiagnostic diagnostic) => _items.Add(diagnostic);

    public void AddRange(IEnumerable<GraphDiagnostic> diagnostics) => _items.AddRange(diagnostics);

    public IEnumerator<GraphDiagnostic> GetEnumerator() => _items.GetEnumerator();

    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
}
