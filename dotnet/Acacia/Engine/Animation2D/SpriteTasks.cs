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
        out SpriteAnimator animator
    )
    {
        animator = null!;
        if (!AnimationTasks.TryResolveTarget(context, target, task, out Entity entity))
            return false;
        if (ComponentRegistry.TryGet<SpriteAnimator>(entity, out SpriteAnimator? found))
        {
            animator = found!;
            return true;
        }

        AnimationTasks.Fail(
            context,
            task,
            AnimationTaskFailureKind.MissingAnimator,
            "The target has no SpriteAnimator."
        );
        return false;
    }
}
