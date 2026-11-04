using Acacia.Engine;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using static Acacia.Engine.Behavior.Bt;

namespace ScriptTestAssembly;

/// <summary>Runs the real <see cref="AgentBrain"/> and native execution through the script lifecycle.</summary>
public sealed partial class BehaviorLifecycleBrain : AgentBrain
{
    internal static readonly List<string> Events = new();
    internal static bool ThrowOnTaskExit;
    internal static float LastLeafDelta;

    internal Blackboard SharedBlackboard => Scratch;

    public BehaviorLifecycleBrain()
    {
        OnTaskExit += (_, e) =>
        {
            Events.Add($"task:{e.Task}:{e.Cause}:{e.Status}:{e.Execution}");
            if (ThrowOnTaskExit)
            {
                throw new InvalidOperationException("exit callback failed");
            }
        };
        OnFeedback += (_, e) => Events.Add($"feedback:{e.Kind}:{e.Value}:{e.Execution}");
    }

    [Task]
    public LayerStatus Quick()
    {
        Events.Add($"quick:{LeafExecution}");
        return LayerStatus.Success;
    }

    [Task]
    public LayerStatus Hold()
    {
        Events.Add($"hold:{LeafExecution}");
        LastLeafDelta = DeltaTime;
        return LayerStatus.Running;
    }

    [Action]
    public void LeaveBusy() => Events.Add("leave:Busy");

    internal static AssetRef<BehaviorGraphAsset> CacheGraph(string initial)
    {
        var builder = new GraphBuilder();
        builder.Fsm("M", initial, root: true)
            .State(initial, onExit: new[] { nameof(LeaveBusy) }, body: "Body");
        builder.Bt("Body").Root(Sequence(Task(nameof(Quick)), Task(nameof(Hold))));
        var id = AssetId.New();
        DataBridge.CacheManaged(id, new BehaviorGraphAsset(builder.Build()));
        return AssetRef<BehaviorGraphAsset>.From(id);
    }
}
