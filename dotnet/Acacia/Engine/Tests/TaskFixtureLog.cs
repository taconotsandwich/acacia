#nullable enable

namespace Acacia.Engine.Tests;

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
