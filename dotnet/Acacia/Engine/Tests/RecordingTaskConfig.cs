#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <param name="Limit">Ticks until the task succeeds; zero runs until something ends it.</param>
/// <param name="Label">Fixture label.</param>
/// <param name="Speed">Fixture speed multiplier.</param>
/// <param name="Loop">Whether the fixture loops.</param>
/// <param name="Mode">Fixture mode.</param>
/// <param name="Slot">Fixture slot.</param>
/// <param name="Graph">Fixture behavior graph reference.</param>
public readonly record struct RecordingTaskConfig(
    int Limit,
    string Label = "idle",
    float Speed = 1.5f,
    bool Loop = true,
    TaskFixtureMode Mode = TaskFixtureMode.Fast,
    TaskFixtureSlot Slot = default,
    AssetRef<BehaviorGraphAsset> Graph = default
);
