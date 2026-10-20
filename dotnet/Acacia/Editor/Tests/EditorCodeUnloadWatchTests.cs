using System.Collections.Concurrent;
using System.Reflection;
using System.Runtime.CompilerServices;
using Acacia.Editor.Diagnostics;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorCodeUnloadWatchTests
{
    private const string Gate = "acacia.tests.editor-code-leak";
    private const string Warning = "The previous editor code is still loaded after a reload.";

    private static readonly string[] Paths = { typeof(LeakingSubscriber).Assembly.Location };

    [Fact]
    public async Task A_reload_that_leaves_the_old_code_loaded_warns_once()
    {
        var warnings = new ConcurrentQueue<string>();
        AppDomain.CurrentDomain.SetData(Gate, Environment.CurrentManagedThreadId);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            (next, var watch) = Reload(warnings.Enqueue);

            AppDomain.CurrentDomain.SetData(Gate, null);
            await watch.WaitAsync(TimeSpan.FromSeconds(30));
            var warning = Assert.Single(warnings);
            Assert.StartsWith(Warning, warning);
            Assert.Contains("a static event, a cache, a thread or a timer", warning);
            Assert.Contains("memory grows with each reload", warning);
        }
        finally
        {
            AppDomain.CurrentDomain.SetData(Gate, null);
            next?.Dispose();
            ForgetLeakedHandlers();
        }
    }

    [Fact]
    public async Task A_reload_that_unloads_the_old_code_does_not_warn()
    {
        var warnings = new ConcurrentQueue<string>();
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            (next, var watch) = Reload(warnings.Enqueue);

            await watch.WaitAsync(TimeSpan.FromSeconds(30));
            Assert.Empty(warnings);
        }
        finally
        {
            next?.Dispose();
        }
    }

    [Fact]
    public void The_warning_counts_the_older_code_still_loaded()
    {
        Assert.Equal(-1, EditorCodeUnloadWatch.Message(0).IndexOf("earlier", StringComparison.Ordinal));
        Assert.EndsWith(" Code from 1 earlier reload is also still loaded.", EditorCodeUnloadWatch.Message(1));
        Assert.EndsWith(" Code from 3 earlier reloads is also still loaded.", EditorCodeUnloadWatch.Message(3));
    }

    // The old session is dropped here, as a reload drops it, so only the
    // watch's weak reference to its load context is left.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (EditorPluginBootstrap.EditorPluginStartupSession Next, Task Watch) Reload(Action<string> warn)
    {
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        var next = EditorPluginBootstrap.ReloadForTesting(first, Paths, warn, out var watch);
        return (next, watch);
    }

    // The leaked handlers stay in the shared event otherwise, and keep their
    // load contexts for the rest of the run.
    private static void ForgetLeakedHandlers()
    {
        var field = typeof(EditorConsole).GetField(
            nameof(EditorConsole.EntryReceived),
            BindingFlags.NonPublic | BindingFlags.Static)!;
        var handlers = (Delegate?)field.GetValue(null);
        foreach (var handler in handlers?.GetInvocationList() ?? Array.Empty<Delegate>())
        {
            if (handler.Method.DeclaringType?.FullName == typeof(LeakingSubscriber).FullName)
            {
                handlers = Delegate.Remove(handlers, handler);
            }
        }

        field.SetValue(null, handlers);
    }

    /// <summary>
    /// The mistake the warning is for: each copy of this editor code that
    /// loads while a test on this thread listens stores a handler in a static
    /// event of the shared Acacia.Editor assembly, which keeps the copy loaded.
    /// </summary>
    public static class LeakingSubscriber
    {
        [OnCodeInitializing]
        private static void Subscribe()
        {
            if (AppDomain.CurrentDomain.GetData(Gate) is int thread && thread == Environment.CurrentManagedThreadId)
            {
                EditorConsole.EntryReceived += Heard;
            }
        }

        private static void Heard(ConsoleLogEntry entry)
        {
        }
    }
}
