#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Who advances an execution. Only the owner of the clock can tick it.</summary>
public enum BehaviorClock : byte
{
    /// <summary>A script advances the execution by ticking it.</summary>
    Manual,

    /// <summary>The frame update advances the execution.</summary>
    Frame,

    /// <summary>The fixed-timestep update advances the execution.</summary>
    Fixed,
}
