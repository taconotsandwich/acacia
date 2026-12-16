#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

internal static class SpriteTasks
{
    internal static bool TryResolve(
        BehaviorTaskContext context,
        AnimatorTarget target,
        string task,
        out Animator2D animator
    )
    {
        animator = null!;
        if (!AnimationTasks.TryResolveTarget(context, target, task, out EntityRef entity))
            return false;
        if (ComponentRegistry.TryGet<Animator2D>(entity.Inner, out Animator2D? found))
        {
            animator = found!;
            return true;
        }

        AnimationTasks.Fail(context, task, AnimationTaskFailureKind.MissingAnimator, "The target has no Animator2D.");
        return false;
    }
}
