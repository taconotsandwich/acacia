namespace Acacia.Engine.Timeline;

/// <summary>
/// A single validator finding with stable authored ids for scoped issues.
/// </summary>
internal readonly record struct TimelineValidationDiagnostic(
    TimelineDiagnosticSeverity Severity,
    string Code,
    string Message,
    TimelineTrackId? TrackId = null,
    TimelineClipId? ClipId = null,
    TimelineBindingId? BindingId = null,
    TimelineMarkerId? MarkerId = null,
    TimelineGroupId? GroupId = null
);
