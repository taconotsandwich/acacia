#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

[BehaviorTaskType("test.enter-throws")]
public sealed class ThrowingEnterTask : BehaviorTask
{
    protected override void Enter(BehaviorTaskContext context) =>
        throw new InvalidOperationException("Enter failed.");

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        TaskFixtureLog.Add(new("tick", context.Execution, 0, context.DeltaTime));
        return LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        TaskFixtureLog.Add(new("exit", context.Execution, 0, context.DeltaTime, cause));
}
