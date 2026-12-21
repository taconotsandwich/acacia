namespace Acacia.Editor.Graphs;

public sealed record GraphDiagnostic
{
    public DiagnosticSeverity Severity { get; init; } = DiagnosticSeverity.Error;

    public string Code { get; init; } = string.Empty;

    public string Message { get; init; } = string.Empty;

    public GraphElementId? Element { get; init; }

    public string? Property { get; init; }

    public IReadOnlyList<GraphQuickFix> Fixes { get; init; } = Array.Empty<GraphQuickFix>();

    public static GraphDiagnostic Error(string code, string message) =>
        new()
        {
            Severity = DiagnosticSeverity.Error,
            Code = code,
            Message = message,
        };

    public static GraphDiagnostic Warning(string code, string message) =>
        new()
        {
            Severity = DiagnosticSeverity.Warning,
            Code = code,
            Message = message,
        };

    public GraphDiagnostic WithElement(GraphElementId element) => this with { Element = element };

    public GraphDiagnostic WithProperty(string property) => this with { Property = property };
}
