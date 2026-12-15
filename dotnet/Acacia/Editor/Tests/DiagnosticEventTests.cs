using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class DiagnosticEventTests
{
    private const string Gate = "acacia.tests.diagnostic-events";
    private const string Entry = """
        {
          "kind": "consoleEntryReceived",
          "entry": {
            "id": 7,
            "timestamp": "2026-10-20T00:00:00Z",
            "frame": 9,
            "level": "Warning",
            "category": "Tests",
            "message": "hello",
            "source": "fixture",
            "stackTrace": null
          }
        }
        """;
    private const string Frame = """
        {
          "kind": "profilerFrameReceived",
          "frame": {
            "frameNumber": 9,
            "totalUs": 2500.0,
            "droppedSpans": 0,
            "phases": {
              "earlyUpdateUs": 100.0,
              "fixedUpdateUs": 0.0,
              "updateUs": 1500.0,
              "lateUpdateUs": 200.0,
              "preRenderUs": 100.0,
              "renderUs": 500.0,
              "postRenderUs": 100.0,
              "fixedUpdateIterations": 1
            },
            "systems": [
              {
                "name": "update",
                "phase": "Update",
                "startUs": 100.0,
                "durationUs": 1500.0,
                "threadIndex": 0,
                "exclusive": false
              }
            ],
            "spans": [],
            "counters": [{"name": "entities", "value": 12}],
            "gauges": [{"name": "frameMs", "value": 2.5}],
            "gpuPasses": []
          }
        }
        """;
    private static readonly string[] Paths = { typeof(Subscriber).Assembly.Location };

    [Fact]
    public void Diagnostics_use_session_handlers_and_drop_them_before_reload()
    {
        var heard = Listen();
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            Assert.Equal(2, first.Events.Count);
            first.RaiseEvent(Entry);
            first.RaiseEvent(Frame);
            Assert.Equal(new[] { "ready", "entry 7 Warning hello", "frame 9 2500 update" }, heard.Lines);
            int? countAtUnload = null;
            var load = (AssemblyLoadContext)heard.Loads[0].Target!;
            load.Unloading += _ => countAtUnload = first.Events.Count;
            next = EditorPluginBootstrap.ReloadForTesting(first, Paths);
            Assert.Equal(0, countAtUnload);
            Assert.Equal(0, first.Events.Count);
            heard.Lines.Clear();
            next.RaiseEvent(Entry);
            next.RaiseEvent(Frame);
            Assert.Equal(new[] { "entry 7 Warning hello", "frame 9 2500 update" }, heard.Lines);
            Assert.Throws<ObjectDisposedException>(() => first.RaiseEvent(Entry));
        }
        finally
        {
            next?.Dispose();
            first.Dispose();
            AppDomain.CurrentDomain.SetData(Gate, null);
        }
    }

    [Fact]
    public void Diagnostic_subscriptions_do_not_keep_unloaded_code_alive()
    {
        var heard = Listen();
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            next = Reload();
            for (int attempt = 0; attempt < 10 && heard.Loads[0].IsAlive; attempt++)
            {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
            }
            Assert.False(heard.Loads[0].IsAlive);
        }
        finally
        {
            next?.Dispose();
            AppDomain.CurrentDomain.SetData(Gate, null);
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static EditorPluginBootstrap.EditorPluginStartupSession Reload()
    {
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        return EditorPluginBootstrap.ReloadForTesting(first, Paths);
    }

    private static Heard Listen()
    {
        var heard = new Heard();
        AppDomain.CurrentDomain.SetData(
            Gate,
            (Environment.CurrentManagedThreadId, (Action<string, AssemblyLoadContext>)heard.Hear)
        );
        return heard;
    }

    private sealed class Heard
    {
        public List<string> Lines { get; } = new();
        public List<WeakReference> Loads { get; } = new();

        public void Hear(string line, AssemblyLoadContext load)
        {
            Lines.Add(line);
            if (line == "ready")
            {
                Loads.Add(new(load));
            }
        }
    }

    public static class Subscriber
    {
        private static void Hear(string line)
        {
            if (
                AppDomain.CurrentDomain.GetData(Gate) is ValueTuple<int, Action<string, AssemblyLoadContext>> gate
                && gate.Item1 == Environment.CurrentManagedThreadId
            )
            {
                gate.Item2(line, AssemblyLoadContext.GetLoadContext(typeof(Subscriber).Assembly)!);
            }
        }

        [OnCodeInitializing]
        private static void Subscribe()
        {
            if (
                AppDomain.CurrentDomain.GetData(Gate) is not ValueTuple<int, Action<string, AssemblyLoadContext>> gate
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
}
