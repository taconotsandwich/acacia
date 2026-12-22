#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <summary>One hook call on a fixture task, with the tick count its instance had reached.</summary>
internal readonly record struct TaskFixtureEvent(
    string Hook,
    ExecutionId Execution,
    int Ticks,
    float DeltaTime,
    ExitCause? Cause = null,
    ulong Value = 0
);
