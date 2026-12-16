#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsSelectionAttempt(
    GraphicsBackendInfo Backend,
    GraphicsSelectionAdapter? Adapter,
    GraphicsSelectionOutcome Outcome,
    string? Detail,
    ulong? ReportedBackendId
);
