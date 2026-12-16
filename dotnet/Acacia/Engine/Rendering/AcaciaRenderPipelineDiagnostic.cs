#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record AcaciaRenderPipelineDiagnostic(
    AcaciaRenderPipelineDiagnosticSeverity Severity,
    string Code,
    string Message
);
