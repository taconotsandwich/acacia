using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace ScriptTestAssembly;

/// <summary>Records the failure an animation task left on the blackboard, where a game would read it.</summary>
[BehaviorTaskType("script-test.report-failure")]
public sealed class BehaviorLifecycleReportFailureTask : BehaviorTask
{
    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        BehaviorLifecycleBrain.Events.Add($"reported:{context.Blackboard.LastAnimationFailure()?.Message}:{context.Execution}");
        return LayerStatus.Running;
    }
}
