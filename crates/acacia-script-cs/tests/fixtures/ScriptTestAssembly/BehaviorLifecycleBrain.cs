using Acacia.Engine.Behavior;

namespace ScriptTestAssembly;

/// <summary>Runs the real <see cref="AgentBrain"/> and native execution through the script lifecycle.</summary>
public sealed partial class BehaviorLifecycleBrain : AgentBrain
{
    internal static readonly List<string> Events = new();
    internal static bool ThrowOnTaskExit;
    internal static float LastLeafDelta;

    /// <summary>What the next <see cref="Hold"/> does to the brain that runs it, once.</summary>
    internal static Action<BehaviorLifecycleBrain>? DuringHold;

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
        Action<BehaviorLifecycleBrain>? during = DuringHold;
        DuringHold = null;
        during?.Invoke(this);
        return LayerStatus.Running;
    }

    /// <summary>Posts an outcome for the activation that runs now.</summary>
    internal void PostToLeaf(ulong value) =>
        Events.Add($"posted:{PostFeedback(LeafExecution, new FeedbackKind(7), value)}");

    [Action]
    public void LeaveBusy() => Events.Add("leave:Busy");
}
