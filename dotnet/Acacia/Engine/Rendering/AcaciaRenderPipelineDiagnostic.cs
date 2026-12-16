#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record AcaciaRenderPipelineDiagnostic(
    AcaciaRenderPipelineDiagnosticSeverity Severity,
    string Code,
    string Message
);
