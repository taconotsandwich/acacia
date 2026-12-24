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
}
