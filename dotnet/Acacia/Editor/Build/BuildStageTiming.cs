namespace Acacia.Editor.Build;

/// <summary>Elapsed time recorded for one stage of a player build.</summary>
public sealed record BuildStageTiming(string Stage, string Component, string Action, TimeSpan Duration);
