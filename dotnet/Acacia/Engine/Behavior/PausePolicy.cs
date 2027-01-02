#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>What happens to the time that passes while an execution is paused.</summary>
public enum PausePolicy : byte
{
    /// <summary>Paused time is discarded, so timers continue where they stopped.</summary>
    Freeze,

    /// <summary>The first evaluation after resuming covers the paused time, so timers keep wall time.</summary>
    CatchUp,
}
