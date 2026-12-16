using System.Runtime.Loader;

namespace Acacia.Editor.Tests;

public static class DiagnosticEventSubscriber
{
    private static void Hear(string line)
    {
        if (
            AppDomain.CurrentDomain.GetData(DiagnosticEventTests.Gate)
                is ValueTuple<int, Action<string, AssemblyLoadContext>> gate
            && gate.Item1 == Environment.CurrentManagedThreadId
        )
        {
            gate.Item2(line, AssemblyLoadContext.GetLoadContext(typeof(DiagnosticEventSubscriber).Assembly)!);
        }
    }

    [OnCodeInitializing]
    private static void Subscribe()
    {
        if (
            AppDomain.CurrentDomain.GetData(DiagnosticEventTests.Gate)
                is not ValueTuple<int, Action<string, AssemblyLoadContext>> gate
            || gate.Item1 != Environment.CurrentManagedThreadId
        )
        {
            return;
        }
        Hear("ready");
        EditorEvents.ConsoleEntryReceived += entry => Hear($"entry {entry.Id} {entry.Level} {entry.Message}");
        EditorEvents.ProfilerFrameReceived += frame =>
            Hear(FormattableString.Invariant($"frame {frame.FrameNumber} {frame.TotalUs} {frame.Systems[0].Name}"));
    }
}
