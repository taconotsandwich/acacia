#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record AcaciaRenderPipelineDiagnostic(
    RenderPipelineDiagnosticSeverity Severity,
    string Code,
    string Message
);
