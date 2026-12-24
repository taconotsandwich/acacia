using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Behavior;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    /// <summary>
    /// Assigns the graph asset loaded last. 0 means it bound; 1 means its one problem is a task type nothing
    /// declares; 2 means its one problem is the hold task's Graph field naming an asset that does not resolve.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "assign_authored_behavior_graph")]
    public static int AssignAuthoredBehaviorGraph(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        try
        {
            brain.SetGraph(_authoredGraph);
            return 0;
        }
        catch (BehaviorContractException failure)
        {
            BehaviorBindingProblem problem = failure.Problems.Single();
            return problem.Kind switch
            {
                BehaviorBindingProblemKind.MissingTaskType => 1,
                BehaviorBindingProblemKind.UnresolvedAsset
                    when problem.Field == nameof(BehaviorLifecycleHoldTask.Config.Graph) => 2,
                _ => 3,
            };
        }
    }

    /// <summary>Bit 1 presses attack, bit 2 finishes it, bit 4 starts the body's pivot.</summary>
    [UnmanagedCallersOnly(EntryPoint = "set_behavior_region_conditions")]
    public static void SetBehaviorRegionConditions(int conditions) =>
        BehaviorLifecycleBrain.RegionConditions = conditions;

    /// <summary>The target the authored graphs name.</summary>
    private static readonly TaskTarget BoundTarget = new(7);

    /// <summary>Binds <see cref="BoundTarget"/> of the brain's engine tasks, as a game script does.</summary>
    [UnmanagedCallersOnly(EntryPoint = "bind_behavior_target")]
    public static int BindBehaviorTarget(ulong gcHandle, ulong entity)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        brain.BindTarget(BoundTarget, new Entity(entity));
        return 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "unbind_behavior_target")]
    public static int UnbindBehaviorTarget(ulong gcHandle)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not BehaviorLifecycleBrain brain)
            return -1;
        brain.UnbindTarget(BoundTarget);
        return 0;
    }

    /// <summary>1 means the owner a task saw is the brain's own entity.</summary>
    [UnmanagedCallersOnly(EntryPoint = "behavior_typed_task_saw_its_owner")]
    public static int BehaviorTypedTaskSawItsOwner(ulong gcHandle)
    {
        MarkScriptThread();
        return MarshalHelper.GetBehaviour(gcHandle) is BehaviorLifecycleBrain brain
            && BehaviorLifecycleHoldTask.OwnerWas(brain.SharedBlackboard, brain.Entity) ? 1 : 0;
    }
}
