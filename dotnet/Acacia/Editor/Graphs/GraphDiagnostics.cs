namespace Acacia.Editor.Graphs;

public sealed class GraphDiagnostics
{
    private readonly List<GraphDiagnostic> _items = new();

    public GraphDiagnostics() { }

    public void Push(GraphDiagnostic diagnostic) => _items.Add(diagnostic);

    public void Extend(IEnumerable<GraphDiagnostic> diagnostics) => _items.AddRange(diagnostics);

    public IEnumerable<GraphDiagnostic> Iter() => _items;

    public IReadOnlyList<GraphDiagnostic> AsSlice() => _items;

    public List<GraphDiagnostic> IntoVec() => new(_items);

    public bool IsEmpty => _items.Count == 0;

    public bool HasErrors => _items.Any(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
}
