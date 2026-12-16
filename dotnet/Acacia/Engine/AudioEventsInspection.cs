namespace Acacia.Engine;

internal sealed record AudioEventsInspection(
    IReadOnlyList<AudioEventInspection> Instances,
    IReadOnlyList<AudioEventParameterInspection> Globals
);
