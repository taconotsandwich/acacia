using System.Collections.Concurrent;
using System.Diagnostics;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorCodeStoppingTests
{
    // Long enough for a few turns of the session, short enough for a test.
    private static readonly TimeSpan Grace = TimeSpan.FromMilliseconds(200);

    [Fact]
    public void A_reload_cuts_off_a_menu_item_that_never_settles_and_names_it()
    {
        var warnings = new ConcurrentQueue<string>();
        var turns = 0;
        async void Loop(CommandContext _)
        {
            while (true)
            {
                await Task.Yield();
                turns++;
            }
        }

        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>(), cancelGrace: Grace);
        first.Invoke(() =>
        {
            EditorCommands.Register(new CommandDescriptor("tests.loop", "Loop", "Tests", ""), Loop);
            EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Tests/Loop", "tests.loop", 0));
            EditorCommands.Execute("tests.loop");
        });

        var waited = Stopwatch.StartNew();
        using var next = EditorPluginBootstrap.ReloadForTesting(first, Array.Empty<string>(), warnings.Enqueue, out _);

        Assert.True(waited.Elapsed >= Grace, $"the reload went on after {waited.Elapsed}, within the grace");
        Assert.NotNull(first.UnloadedContext);
        var warning = Assert.Single(warnings);
        Assert.Contains("cut off: menu item 'Tests/Loop'.", warning);
        Assert.Contains("had 0.2 s to end", warning);
        var cut = turns;
        Assert.Equal(0, next.Tick().Ran);
        Assert.Equal(cut, turns);
    }

    [Fact]
    public void A_callback_that_ends_when_stopping_is_cancelled_settles_without_a_report()
    {
        var warnings = new ConcurrentQueue<string>();
        var steps = new List<string>();
        async void Cooperate(CommandContext _)
        {
            try
            {
                await Task.Delay(Timeout.Infinite, EditorApplication.Stopping);
            }
            catch (OperationCanceledException)
            {
                steps.Add("cancelled");
            }
            await Task.Yield();
            steps.Add("cleaned up");
        }

        // A grace the work never needs in full: had it not settled, the
        // reload would report it.
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(
            Array.Empty<string>(),
            cancelGrace: TimeSpan.FromSeconds(30)
        );
        first.Invoke(() =>
        {
            EditorCommands.Register(new CommandDescriptor("tests.cooperate", "Cooperate", "Tests", ""), Cooperate);
            EditorCommands.Execute("tests.cooperate");
        });
        Assert.Equal(0, first.Tick().Ran);
        Assert.Empty(steps);

        using var next = EditorPluginBootstrap.ReloadForTesting(first, Array.Empty<string>(), warnings.Enqueue, out _);

        Assert.Equal(new[] { "cancelled", "cleaned up" }, steps);
        Assert.Empty(warnings);
        Assert.NotNull(first.UnloadedContext);
    }

    [Fact]
    public void A_closed_context_drops_what_is_posted_or_sent_to_it()
    {
        var context = new EditorSessionContext();
        var ran = new List<string>();
        context.Post(_ => ran.Add("before"), null);

        // Work no callback name covers is still reported.
        Assert.Equal(new[] { "work posted to the editor thread" }, context.Close());
        context.Post(_ => ran.Add("posted"), null);
        context.Send(_ => ran.Add("sent"), null);

        Assert.Equal(0, context.Pump());
        Assert.Empty(ran);
    }

    [Fact]
    public void A_failed_stop_clears_the_session_so_ticks_stop_and_a_later_reload_works()
    {
        var paths = EditorPluginPaths.None;
        try
        {
            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            EditorPluginBootstrap.CommitPendingSession("{}");
            var first = EditorPluginBootstrap.CurrentSessionForTesting()!;
            first.Invoke(() => SynchronizationContext.Current!.Post(_ => { }, null));

            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            var stopCode = RunOnOtherThread(EditorPluginBootstrap.StopPendingSession);
            Assert.Equal(-2, stopCode);
            Assert.Null(EditorPluginBootstrap.CurrentSessionForTesting());
            Assert.Equal(0, EditorPluginBootstrap.TickCurrentSession());
            Assert.NotNull(first.UnloadedContext);
            EditorPluginBootstrap.FreePendingSession();

            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            EditorPluginBootstrap.CommitPendingSession("{}");
            Assert.NotNull(EditorPluginBootstrap.CurrentSessionForTesting());
            Assert.NotSame(first, EditorPluginBootstrap.CurrentSessionForTesting());
        }
        finally
        {
            EditorPluginBootstrap.ShutdownSessions();
        }
    }

    [Fact]
    public void A_failed_shutdown_clears_the_session_so_ticks_stop()
    {
        var paths = EditorPluginPaths.None;
        try
        {
            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            EditorPluginBootstrap.CommitPendingSession("{}");
            var first = EditorPluginBootstrap.CurrentSessionForTesting()!;
            first.Invoke(() => SynchronizationContext.Current!.Post(_ => { }, null));

            var shutdownCode = RunOnOtherThread(EditorPluginBootstrap.ShutdownSessions);
            Assert.Equal(-2, shutdownCode);
            Assert.Null(EditorPluginBootstrap.CurrentSessionForTesting());
            Assert.Equal(0, EditorPluginBootstrap.TickCurrentSession());
            Assert.NotNull(first.UnloadedContext);
        }
        finally
        {
            EditorPluginBootstrap.ShutdownSessions();
        }
    }

    [Fact]
    public void A_failed_commit_unloads_the_half_started_session_and_preserves_windows()
    {
        var paths = EditorPluginPaths.None;
        try
        {
            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            EditorPluginBootstrap.CommitPendingSession("{}");
            var first = EditorPluginBootstrap.CurrentSessionForTesting()!;
            first.Invoke(() =>
            {
                EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("tests.kept", "Kept", "Tests", DockArea.Right),
                    () => new KeptWindow()
                );
                var window = EditorWindows.Open<KeptWindow>();
                window.Kept = "saved";
            });

            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            var commitError = Assert.ThrowsAny<Exception>(() =>
                RunOnOtherThread(() =>
                {
                    EditorPluginBootstrap.CommitPendingSession("{}");
                    return 0;
                })
            );
            Assert.IsType<EditorBridgeUnavailableException>(commitError);
            Assert.Null(EditorPluginBootstrap.CurrentSessionForTesting());
            Assert.Equal(0, EditorPluginBootstrap.TickCurrentSession());
            EditorPluginBootstrap.FreePendingSession();

            EditorPluginBootstrap.PrepareStartupSessionForTesting(paths);
            Assert.Equal(0, EditorPluginBootstrap.StopPendingSession());
            EditorPluginBootstrap.CommitPendingSession("{}");
            var recovered = EditorPluginBootstrap.CurrentSessionForTesting()!;
            var restored = string.Empty;
            recovered.Invoke(() =>
            {
                EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("tests.kept", "Kept", "Tests", DockArea.Right),
                    () => new KeptWindow()
                );
                var window = EditorWindows.Open<KeptWindow>();
                restored = window.Kept;
            });
            Assert.Equal("saved", restored);
        }
        finally
        {
            EditorPluginBootstrap.ShutdownSessions();
        }
    }

    private sealed class KeptWindow : EditorWindow
    {
        public string Kept = "fresh";
    }

    private static int RunOnOtherThread(Func<int> action)
    {
        var result = int.MinValue;
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                result = action();
            }
            catch (Exception error)
            {
                failure = error;
            }
        });
        thread.Start();
        thread.Join();
        if (failure is not null)
            throw failure;
        return result;
    }
}
