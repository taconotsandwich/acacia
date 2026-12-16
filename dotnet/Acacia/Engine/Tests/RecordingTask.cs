#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

[BehaviorTaskType("test.recording", Category = "Test", Tooltip = "Records its lifecycle.")]
public sealed class RecordingTask : BehaviorTask<RecordingTaskConfig>
{
    internal const string ConfigKey = "recording.config";
    internal const string OwnerKey = "recording.owner";
    internal const string EntriesKey = "recording.entries";

    private int _ticks;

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
