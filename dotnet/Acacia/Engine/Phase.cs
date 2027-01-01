namespace Acacia.Engine;

/// <summary>The points of a frame at which the engine resumes async waits.</summary>
internal enum Phase : byte
{
    /// <summary>Once per frame, before its scripts run.</summary>
    EarlyUpdate = 0,

    /// <summary>Once per fixed step, before the step's <c>IFixedUpdate</c> callbacks.</summary>
    FixedUpdate = 1,

    /// <summary>Once per frame, drawn or not, after everything else in it.</summary>
    EndOfFrame = 2,
}
