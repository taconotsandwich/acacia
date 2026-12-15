using System.Runtime.Loader;

namespace Acacia.Editor.Tests;

/// <summary>
/// Each editor session loads its own copy of this assembly, and the copy
/// subscribes from <c>[OnCodeInitializing]</c> while a test on this thread
/// listens. Only shared runtime types cross from the copy to the test.
/// </summary>
public static class EventSubscriber
{
    private static Action<string, AssemblyLoadContext>? Listener() =>
        AppDomain.CurrentDomain.GetData(EditorEventsTests.Gate)
            is ValueTuple<int, Action<string, AssemblyLoadContext>> gate
        && gate.Item1 == Environment.CurrentManagedThreadId
            ? gate.Item2
            : null;

    private static void Hear(string line) =>
        Listener()?.Invoke(line, AssemblyLoadContext.GetLoadContext(typeof(EventSubscriber).Assembly)!);

    [OnCodeInitializing]
    private static void Subscribe()
    {
        if (Listener() is null)
        {
            return;
        }

        Hear("subscribed");
        EditorEvents.UndoChanged += () => Hear("first");
        EditorEvents.UndoChanged += () => Hear("second");
        EditorEvents.PlayModeChanged += state => Hear("play mode " + state);
    }
}
