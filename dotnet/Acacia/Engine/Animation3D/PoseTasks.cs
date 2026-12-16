#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

internal static class PoseTasks
{
    internal static bool TryResolve(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out Animator3D animator
    )
    {
        animator = null!;
        if (!AnimationTasks.TryResolveTarget(context, target, task, out EntityRef entity))
            return false;
        if (ComponentRegistry.TryGet<Animator3D>(entity.Inner, out Animator3D? found))
        {
            animator = found!;
            return true;
        }

        AnimationTasks.Fail(context, task, AnimationTaskFailureKind.MissingAnimator, "The target has no Animator3D.");
        return false;
    }

    internal static AnimationState State(AnimationNodeId channel, AnimationStateIndex index)
    {
        if (index.Value > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(index), index.Value, "No channel has that many states.");
        return new AnimationState(channel, (ushort)index.Value, string.Empty);
    }
}
