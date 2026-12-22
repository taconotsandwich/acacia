#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <summary>Holds until the feedback for its own execution arrives, then succeeds.</summary>
[BehaviorTaskType("test.await-feedback")]
public sealed class AwaitFeedbackTask : BehaviorTask
{
    private bool _answered;

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        TaskFixtureLog.Add(new("tick", context.Execution, _answered ? 1 : 0, context.DeltaTime));
        return _answered ? LayerStatus.Success : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        TaskFixtureLog.Add(new("exit", context.Execution, _answered ? 1 : 0, context.DeltaTime, cause));

    protected override void Feedback(BehaviorTaskContext context, FeedbackKind kind, ulong value) => _answered = true;
}
