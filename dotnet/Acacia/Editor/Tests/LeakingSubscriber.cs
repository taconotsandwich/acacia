namespace Acacia.Editor.Tests;

/// <summary>
/// The mistake the warning is for: each copy of this editor code that
/// loads while a test on this thread listens stores a handler in a shared
/// cache, which keeps the copy loaded.
/// </summary>
public static class LeakingSubscriber
{
    [OnCodeInitializing]
    private static void Subscribe()
    {
        if (
            AppDomain.CurrentDomain.GetData(EditorCodeUnloadWatchTests.Gate) is int thread
            && thread == Environment.CurrentManagedThreadId
            && AppDomain.CurrentDomain.GetData(EditorCodeUnloadWatchTests.Gate + ".handlers") is List<Action> handlers
        )
        {
            handlers.Add(Heard);
        }
    }

    private static void Heard() { }
}
