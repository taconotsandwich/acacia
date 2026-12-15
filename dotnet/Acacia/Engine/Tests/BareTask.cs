#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

[BehaviorTaskType("test.bare")]
public sealed class BareTask : BehaviorTask
{
    protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Success;
}
