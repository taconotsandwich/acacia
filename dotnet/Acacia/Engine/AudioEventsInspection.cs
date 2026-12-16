namespace Acacia.Engine;

public sealed record AudioEventsInspection(
    IReadOnlyList<AudioEventInspection> Instances,
    IReadOnlyList<AudioEventParameterInspection> Globals
);
