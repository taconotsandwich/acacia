#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsSelectionAttempt(
    GraphicsBackendInfo Backend,
    GraphicsSelectionAdapter? Adapter,
    GraphicsSelectionOutcome Outcome,
    string? Detail,
    ulong? ReportedBackendId
);
