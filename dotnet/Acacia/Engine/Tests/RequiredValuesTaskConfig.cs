#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

public readonly record struct RequiredValuesTaskConfig(
    AssetRef<BehaviorGraphAsset> Graph,
    TaskFixtureSlot Slot,
    TaskFixtureMode Mode,
    string Label,
    bool Flag,
    float Rate
);
