#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

public enum TaskFixtureMode
{
    Slow,
    Fast,
}

public readonly record struct TaskFixtureSlot(uint Value);

/// <summary>One hook call on a fixture task, with the tick count its instance had reached.</summary>
internal readonly record struct TaskFixtureEvent(
    string Hook,
    ulong Execution,
    int Ticks,
    float DeltaTime,
    ExitCause? Cause = null,
    ulong Value = 0);

/// <summary>Collects hook calls per test, so tests running in parallel do not see each other's tasks.</summary>
internal static class TaskFixtureLog
{
    private static readonly AsyncLocal<List<TaskFixtureEvent>?> Current = new();

    internal static List<TaskFixtureEvent> Start()
    {
        var events = new List<TaskFixtureEvent>();
        Current.Value = events;
        return events;
    }

    internal static void Add(TaskFixtureEvent entry) => Current.Value?.Add(entry);
}

[BehaviorTaskType("test.recording", Category = "Test", Tooltip = "Records its lifecycle.")]
public sealed class RecordingTask : BehaviorTask<RecordingTask.Config>
{
    internal const string ConfigKey = "recording.config";
    internal const string OwnerKey = "recording.owner";
    internal const string EntriesKey = "recording.entries";

    private int _ticks;

    /// <param name="Limit">Ticks until the task succeeds; zero runs until something ends it.</param>
    public readonly record struct Config(
        int Limit,
        string Label = "idle",
        float Speed = 1.5f,
        bool Loop = true,
        TaskFixtureMode Mode = TaskFixtureMode.Fast,
        TaskFixtureSlot Slot = default,
        AssetRef<BehaviorGraphAsset> Graph = default);

    protected override void Enter(BehaviorTaskContext context)
    {
        context.Blackboard.Set(ConfigKey, Configuration);
        context.Blackboard.Set(OwnerKey, context.Owner);
        context.Blackboard.Set(EntriesKey, context.Blackboard.GetOrDefault(EntriesKey, 0) + 1);
        TaskFixtureLog.Add(new("enter", context.Execution, _ticks, context.DeltaTime));
    }

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        _ticks++;
        TaskFixtureLog.Add(new("tick", context.Execution, _ticks, context.DeltaTime));
        return Configuration.Limit > 0 && _ticks >= Configuration.Limit ? LayerStatus.Success : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        TaskFixtureLog.Add(new("exit", context.Execution, _ticks, context.DeltaTime, cause));

    protected override void Feedback(BehaviorTaskContext context, uint kind, ulong value) =>
        TaskFixtureLog.Add(new("feedback", context.Execution, _ticks, context.DeltaTime, Value: value));
}

[BehaviorTaskType("test.bare")]
public sealed class BareTask : BehaviorTask
{
    protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Success;
}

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

[BehaviorTaskType("test.required-values")]
public sealed class RequiredValuesTask : BehaviorTask<RequiredValuesTask.Config>
{
    public readonly record struct Config(
        AssetRef<BehaviorGraphAsset> Graph,
        TaskFixtureSlot Slot,
        TaskFixtureMode Mode,
        string Label,
        bool Flag,
        float Rate);

    protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Running;
}
