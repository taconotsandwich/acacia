using Acacia.Engine.Behavior;

namespace ScriptTestAssembly;

/// <summary>Leaves of a gameplay FSM and a body FSM running side by side under one root Parallel.</summary>
public sealed partial class BehaviorLifecycleBrain
{
    internal static int RegionConditions;

    [Condition]
    public bool AttackPressed() => (RegionConditions & 1) != 0;

    [Condition]
    public bool AttackFinished() => (RegionConditions & 2) != 0;

    [Condition]
    public bool BodyPivot() => (RegionConditions & 4) != 0;

    [Task]
    public LayerStatus GroundedWork()
    {
        Events.Add($"grounded:{LeafExecution}");
        return LayerStatus.Running;
    }

    [Task]
    public LayerStatus LocomotionWork()
    {
        Events.Add($"locomotion:{LeafExecution}");
        return LayerStatus.Running;
    }

    [Task]
    public LayerStatus PivotWork()
    {
        Events.Add($"pivot:{LeafExecution}");
        return LayerStatus.Running;
    }

    [Action]
    public void LeaveAttacking() => Events.Add("leave:Attacking");

    [Action]
    public void LeavePivot() => Events.Add("leave:Pivot");
}
