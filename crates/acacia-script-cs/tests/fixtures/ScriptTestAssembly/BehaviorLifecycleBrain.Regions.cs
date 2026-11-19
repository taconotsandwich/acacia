using Acacia.Engine;
using Acacia.Engine.Behavior;
using static Acacia.Engine.Behavior.Bt;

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

    internal static AssetRef<BehaviorGraphAsset> CacheRegionsGraph()
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Parallel(ParallelPolicy.RequireAll, Run("Gameplay"), Run("Body")));

        var gameplay = builder.Fsm("Gameplay", "Grounded");
        gameplay.State("Grounded", body: "GroundedTree");
        gameplay.State("Attacking", onExit: new[] { nameof(LeaveAttacking) }, body: "AttackingTree");
        gameplay.Transition("Grounded", "Attacking", condition: nameof(AttackPressed));
        gameplay.Transition("Attacking", "Grounded", condition: nameof(AttackFinished));
        gameplay.Transition("Attacking", "Grounded", on: LayerStatus.Success);

        var body = builder.Fsm("Body", "Locomotion");
        body.State("Locomotion", body: "LocomotionTree");
        body.State("Pivot", onExit: new[] { nameof(LeavePivot) }, body: "PivotTree");
        body.Transition("Locomotion", "Pivot", condition: nameof(BodyPivot));

        builder.Bt("GroundedTree").Root(Task(nameof(GroundedWork)));
        builder.Bt("AttackingTree").Root(Task(
            "script-test.hold",
            BehaviorTaskConfig.Empty.With(nameof(BehaviorLifecycleHoldTask.Config.Label), BehaviorTaskValue.String("regions"))));
        builder.Bt("LocomotionTree").Root(Task(nameof(LocomotionWork)));
        builder.Bt("PivotTree").Root(Task(nameof(PivotWork)));

        var id = AssetId.New();
        DataBridge.CacheManaged(id, new BehaviorGraphAsset(builder.Build()));
        return AssetRef<BehaviorGraphAsset>.From(id);
    }
}
