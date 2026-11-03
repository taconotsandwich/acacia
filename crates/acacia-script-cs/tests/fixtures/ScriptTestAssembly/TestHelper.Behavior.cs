using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    [UnmanagedCallersOnly(EntryPoint = "create_behavior_lifecycle_brain")]
    public static ulong CreateBehaviorLifecycleBrain()
    {
        EnsureGeneratedRuntime();
        MarkScriptThread();
        BehaviorLifecycleBrain.Events.Clear();
        BehaviorLifecycleBrain.ThrowOnTaskExit = false;
        return MarshalHelper.Alloc(
            new BehaviorLifecycleBrain { Graph = BehaviorLifecycleBrain.CacheGraph("Busy") });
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

    [UnmanagedCallersOnly(EntryPoint = "swap_behavior_lifecycle_brain")]
    public static int SwapBehaviorLifecycleBrain(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            return brain.SetGraph(BehaviorLifecycleBrain.CacheGraph("Replacement")) ? 0 : -3;
        }
        catch
        {
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "throw_on_behavior_lifecycle_exit")]
    public static void ThrowOnBehaviorLifecycleExit(int value)
    {
        BehaviorLifecycleBrain.ThrowOnTaskExit = value != 0;
    }
}
