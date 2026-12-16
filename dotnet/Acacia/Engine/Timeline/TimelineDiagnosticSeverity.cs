namespace Acacia.Engine.Timeline;

/// <summary>
/// Severity of a <see cref="TimelineValidationDiagnostic"/>.
/// </summary>
internal enum TimelineDiagnosticSeverity : byte
{
    /// <summary>Rule violation that breaks playback or evaluation. Should fail loud.</summary>
    Error = 0,

    /// <summary>Authoring smell that does not break playback but produces nothing useful.</summary>
    Warning = 1,
}
