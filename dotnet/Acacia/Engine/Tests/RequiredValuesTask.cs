#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

[BehaviorTaskType("test.required-values")]
public sealed class RequiredValuesTask : BehaviorTask<RequiredValuesTaskConfig>
{
    protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Running;
}
