
#nullable enable


namespace Acacia.Engine.Behavior;

/// <summary>The kind of a region within a behavior graph.</summary>
public enum RegionKind
{
    /// <summary>A finite state machine region.</summary>
    Fsm,

    /// <summary>A behavior-tree region.</summary>
    BehaviorTree,
}
