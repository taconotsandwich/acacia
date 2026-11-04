using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Behavior;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    [UnmanagedCallersOnly(EntryPoint = "create_behavior_typed_task_brain")]
    public static ulong CreateBehaviorTypedTaskBrain() =>
        AllocBehaviorLifecycleBrain(BehaviorLifecycleHoldTask.CacheGraph());

    [UnmanagedCallersOnly(EntryPoint = "create_behavior_unbound_task_brain")]
    public static ulong CreateBehaviorUnboundTaskBrain() =>
        AllocBehaviorLifecycleBrain(BehaviorLifecycleHoldTask.CacheGraph(AssetId.New()));

    [UnmanagedCallersOnly(EntryPoint = "create_behavior_regions_brain")]
    public static ulong CreateBehaviorRegionsBrain() =>
        AllocBehaviorLifecycleBrain(BehaviorLifecycleBrain.CacheRegionsGraph());

    /// <summary>Bit 1 presses attack, bit 2 finishes it, bit 4 starts the body's pivot.</summary>
    [UnmanagedCallersOnly(EntryPoint = "set_behavior_region_conditions")]
    public static void SetBehaviorRegionConditions(int conditions) =>
        BehaviorLifecycleBrain.RegionConditions = conditions;

    /// <summary>1 means the owner a task saw is the brain's own entity.</summary>
    [UnmanagedCallersOnly(EntryPoint = "behavior_typed_task_saw_its_owner")]
    public static int BehaviorTypedTaskSawItsOwner(ulong gcHandle)
    {
        MarkScriptThread();
        return MarshalHelper.GetBehaviour(gcHandle) is BehaviorLifecycleBrain brain
            && BehaviorLifecycleHoldTask.OwnerWas(brain.SharedBlackboard, brain.Entity) ? 1 : 0;
    }

    /// <summary>1 means assigning a graph whose task names a missing asset failed, naming the field.</summary>
    [UnmanagedCallersOnly(EntryPoint = "assign_behavior_unbound_task_graph")]
    public static int AssignBehaviorUnboundTaskGraph(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.SetGraph(BehaviorLifecycleHoldTask.CacheGraph(AssetId.New()));
            return 0;
        }
        catch (BehaviorContractException failure)
        {
            BehaviorBindingProblem problem = failure.Problems.Single();
            return problem.Kind == BehaviorBindingProblemKind.UnresolvedAsset
                && problem.Field == nameof(BehaviorLifecycleHoldTask.Config.Graph) ? 1 : 2;
        }
    }

    private static ulong AllocBehaviorLifecycleBrain(AssetRef<BehaviorGraphAsset> graph)
    {
        EnsureGeneratedRuntime();
        MarkScriptThread();
        BehaviorLifecycleBrain.Events.Clear();
        BehaviorLifecycleBrain.ThrowOnTaskExit = false;
        BehaviorLifecycleBrain.LastLeafDelta = 0f;
        BehaviorLifecycleBrain.RegionConditions = 0;
        return MarshalHelper.Alloc(new BehaviorLifecycleBrain { Graph = graph });
    }
}
