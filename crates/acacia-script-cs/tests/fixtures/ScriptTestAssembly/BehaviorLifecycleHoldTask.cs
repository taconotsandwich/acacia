using Acacia.Engine;
using Acacia.Engine.Behavior;
using static Acacia.Engine.Behavior.Bt;

namespace ScriptTestAssembly;

/// <summary>Runs a typed task through the real runner and records what each hook saw.</summary>
[BehaviorTaskType("script-test.hold")]
public sealed class BehaviorLifecycleHoldTask : BehaviorTask<BehaviorLifecycleHoldTask.Config>
{
    private static readonly BlackboardKey<Entity> OwnerKey = new("script-test.owner");

    internal const ulong FinishValue = 99;

    private int _ticks;
    private bool _finished;

    public readonly record struct Config(string Label, float Speed = 2f, AssetRef<BehaviorGraphAsset> Graph = default);

    protected override void Enter(BehaviorTaskContext context)
    {
        context.Blackboard.Set(OwnerKey, context.Owner);
        BehaviorLifecycleBrain.Events.Add($"enter:{Configuration.Label}:{Configuration.Speed}:{context.Execution}");
    }

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        _ticks++;
        BehaviorLifecycleBrain.LastLeafDelta = context.DeltaTime;
        BehaviorLifecycleBrain.Events.Add($"tick:{_ticks}:{context.Execution}");
        return _finished ? LayerStatus.Success : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        BehaviorLifecycleBrain.Events.Add($"exit:{cause}:{context.Execution}");

    protected override void Feedback(BehaviorTaskContext context, FeedbackKind kind, ulong value)
    {
        _finished = value == FinishValue;
        BehaviorLifecycleBrain.Events.Add($"hook:{kind}:{value}:{context.Execution}");
    }

    internal static bool OwnerWas(Blackboard blackboard, Entity entity) =>
        blackboard.TryGet(OwnerKey, out Entity owner) && owner.Equals(entity);

    internal static AssetRef<BehaviorGraphAsset> CacheGraph(AssetId dependency = default)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Task(
            "script-test.hold",
            BehaviorTaskConfig.Empty
                .With(nameof(Config.Label), BehaviorTaskValue.String("typed"))
                .With(nameof(Config.Graph), BehaviorTaskValue.AssetRef(dependency))));
        var id = AssetId.New();
        DataBridge.CacheManaged(id, new BehaviorGraphAsset(builder.Build()));
        return AssetRef<BehaviorGraphAsset>.From(id);
    }
}
