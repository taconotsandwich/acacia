#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

/// <summary>
/// Drives the deferred-swap-from-inside-a-leaf path. Its graph is a pure
/// behavior-tree (BT root) whose single Task is the <see cref="Work"/> leaf.
/// A BT root ticks its task on the very first frame, which keeps the swap
/// tests free of the FSM "enter on frame 1, body runs from frame 2" subtlety.
/// </summary>
public sealed partial class WorkerBrain : AgentBrain
{
    public int WorkTicks;
    public AssetRef<BehaviorGraphAsset> SwapTo;
    public bool RequestSwap;
    public bool SwapReturn;

    // Captured from inside the leaf to prove the leaf runs against this instance
    // / entity (instance-bound delegates, not a shared static).
    public int LeafInstanceHash;
    public ulong LeafEntityBits;
    public string? LeafType;

    internal Func<AssetRef<BehaviorGraphAsset>, bool>? GraphSwapRequest;

    [Task]
    public LayerStatus Work()
    {
        WorkTicks++;
        LeafInstanceHash = System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(this);
        LeafEntityBits = Entity.Inner.Bits;
        LeafType = GetType().Name;

        if (RequestSwap)
        {
            RequestSwap = false;
            SwapReturn = GraphSwapRequest?.Invoke(SwapTo)
                ?? throw new InvalidOperationException("No managed brain driver is registered.");
        }

        return Success;
    }

    public static BehaviorGraphAsset BuildGraph()
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Bt.Task(nameof(Work)));
        return new BehaviorGraphAsset(builder.Build());
    }
}
