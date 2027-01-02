using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    private static AssetRef<BehaviorGraphAsset> _authoredGraph;

    /// <summary>
    /// Loads a compiled graph asset the way an imported one loads, and keeps it for the next brain or
    /// graph replacement.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "cache_authored_behavior_graph")]
    public static unsafe int CacheAuthoredBehaviorGraph(byte* payload, int length)
    {
        EnsureGeneratedRuntime();
        var id = AssetId.New();
        _authoredGraph = AssetRef<BehaviorGraphAsset>.From(id);
        return DataBridge.CacheDataAsset(id, new ReadOnlySpan<byte>(payload, length));
    }

    [UnmanagedCallersOnly(EntryPoint = "create_authored_behavior_brain")]
    public static ulong CreateAuthoredBehaviorBrain()
    {
        EnsureGeneratedRuntime();
        MarkScriptThread();
        BehaviorLifecycleBrain.Events.Clear();
        BehaviorLifecycleBrain.ThrowOnTaskExit = false;
        BehaviorLifecycleBrain.LastLeafDelta = 0f;
        BehaviorLifecycleBrain.DuringHold = null;
        BehaviorLifecycleBrain.RegionConditions = 0;
        return MarshalHelper.Alloc(new BehaviorLifecycleBrain());
    }

    /// <summary>
    /// Gives a brain the graph asset loaded last. A brain holds its graph in its script blob, so it can
    /// take one only once attached.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "assign_behavior_lifecycle_brain_graph")]
    public static int AssignBehaviorLifecycleBrainGraph(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        brain.Graph = _authoredGraph;
        return 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "take_behavior_lifecycle_events")]
    public static unsafe int TakeBehaviorLifecycleEvents(byte* buffer, int capacity)
    {
        byte[] text = System.Text.Encoding.UTF8.GetBytes(string.Join('\n', BehaviorLifecycleBrain.Events));
        BehaviorLifecycleBrain.Events.Clear();
        if (text.Length > capacity)
        {
            return -1;
        }

        new ReadOnlySpan<byte>(text).CopyTo(new Span<byte>(buffer, capacity));
        return text.Length;
    }

    [UnmanagedCallersOnly(EntryPoint = "set_behavior_lifecycle_brain_enabled")]
    public static int SetBehaviorLifecycleBrainEnabled(ulong gcHandle, int enabled)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.Enabled = enabled != 0;
            return 0;
        }
        catch
        {
            return -2;
        }
    }

    /// <summary>Stops with a throwing exit callback; 1 means the failure surfaced after the stop finished.</summary>
    [UnmanagedCallersOnly(EntryPoint = "stop_behavior_lifecycle_brain_with_throwing_callback")]
    public static int StopBehaviorLifecycleBrainWithThrowingCallback(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        BehaviorLifecycleBrain.ThrowOnTaskExit = true;
        try
        {
            brain.Stop();
            return 0;
        }
        catch (InvalidOperationException)
        {
            return brain.Phase == Acacia.Engine.Behavior.ExecutionPhase.Stopped ? 1 : 2;
        }
        finally
        {
            BehaviorLifecycleBrain.ThrowOnTaskExit = false;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "restart_behavior_lifecycle_brain")]
    public static int RestartBehaviorLifecycleBrain(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.Reset();
            return (int)brain.Phase;
        }
        catch
        {
            return -2;
        }
    }

    /// <summary>Replaces the brain's graph with the graph asset loaded last.</summary>
    [UnmanagedCallersOnly(EntryPoint = "swap_behavior_lifecycle_brain")]
    public static int SwapBehaviorLifecycleBrain(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            return brain.SetGraph(_authoredGraph) ? 0 : -3;
        }
        catch
        {
            return -2;
        }
    }

    /// <summary>Ticks from a script; 1 means the brain's clock refused the tick.</summary>
    [UnmanagedCallersOnly(EntryPoint = "tick_behavior_lifecycle_brain")]
    public static int TickBehaviorLifecycleBrain(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.Tick(0.016f);
            return 0;
        }
        catch (InvalidOperationException)
        {
            return 1;
        }
        catch
        {
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "configure_behavior_lifecycle_brain_clock")]
    public static int ConfigureBehaviorLifecycleBrainClock(ulong gcHandle, int clock, uint tickInterval)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.ConfigureClock((BehaviorClock)clock, (int)tickInterval);
            return 0;
        }
        catch
        {
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "post_behavior_lifecycle_feedback")]
    public static int PostBehaviorLifecycleFeedback(ulong gcHandle, ulong execution, uint kind, ulong value)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            return (int)brain.PostFeedback(new ExecutionId(execution), new FeedbackKind(kind), value);
        }
        catch
        {
            return -2;
        }
    }

    /// <summary>Has the next hold post an outcome for its own activation.</summary>
    [UnmanagedCallersOnly(EntryPoint = "post_behavior_feedback_from_hold")]
    public static void PostBehaviorFeedbackFromHold(ulong value) =>
        BehaviorLifecycleBrain.DuringHold = brain => brain.PostToLeaf(value);

    /// <summary>Has the next hold replace its brain's graph with the graph asset loaded last.</summary>
    [UnmanagedCallersOnly(EntryPoint = "swap_behavior_graph_from_hold")]
    public static void SwapBehaviorGraphFromHold() =>
        BehaviorLifecycleBrain.DuringHold = brain =>
            BehaviorLifecycleBrain.Events.Add($"asked:{brain.SetGraph(_authoredGraph)}");

    [UnmanagedCallersOnly(EntryPoint = "behavior_lifecycle_brain_rejected_ticks")]
    public static int BehaviorLifecycleBrainRejectedTicks(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            return (int)brain.RejectedTicks;
        }
        catch
        {
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "behavior_lifecycle_last_leaf_delta")]
    public static float BehaviorLifecycleLastLeafDelta() => BehaviorLifecycleBrain.LastLeafDelta;

    [UnmanagedCallersOnly(EntryPoint = "throw_on_behavior_lifecycle_exit")]
    public static void ThrowOnBehaviorLifecycleExit(int value)
    {
        BehaviorLifecycleBrain.ThrowOnTaskExit = value != 0;
    }
}
