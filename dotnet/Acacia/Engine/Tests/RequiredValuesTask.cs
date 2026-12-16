#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

[BehaviorTaskType("test.required-values")]
public sealed class RequiredValuesTask : BehaviorTask<RequiredValuesTask.Config>
{
    public readonly record struct Config(
        AssetRef<BehaviorGraphAsset> Graph,
        TaskFixtureSlot Slot,
        TaskFixtureMode Mode,
        string Label,
        bool Flag,
        float Rate
    );

    protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Running;
}
