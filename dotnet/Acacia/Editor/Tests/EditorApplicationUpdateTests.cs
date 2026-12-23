using System.Runtime.CompilerServices;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorApplicationUpdateTests
{
    [Fact]
    public void Update_runs_every_tick_until_removed_and_a_delayed_call_runs_once_at_the_next()
    {
        var calls = new List<string>();
        void Update() => calls.Add("update");
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        session.Invoke(() =>
        {
            EditorApplication.Update += Update;
            EditorApplication.DelayCall(() =>
            {
                calls.Add("delayed");
                EditorApplication.DelayCall(() => calls.Add("next"));
            });
        });
        Assert.Empty(calls);

        Assert.Equal(2, session.Tick());
        Assert.Equal(new[] { "delayed", "update" }, calls);
        Assert.Equal(2, session.Tick());
        Assert.Equal(new[] { "delayed", "update", "next", "update" }, calls);

        session.Invoke(() => EditorApplication.Update -= Update);
        Assert.Equal(0, session.Tick());
        Assert.Equal(4, calls.Count);
    }

    [Fact]
    public void A_handler_that_throws_leaves_the_others_running()
    {
        var calls = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        session.Invoke(() =>
        {
            EditorApplication.DelayCall(() => throw new InvalidOperationException("delayed fails"));
            EditorApplication.DelayCall(() => calls.Add("delayed"));
            EditorApplication.Update += () => throw new InvalidOperationException("update fails");
            EditorApplication.Update += () => calls.Add("update");
        });

        Assert.Equal(4, session.Tick());
        Assert.Equal(new[] { "delayed", "update" }, calls);
        Assert.Equal(2, session.Tick());
        Assert.Equal(new[] { "delayed", "update", "update" }, calls);
    }

    [Fact]
    public void Registering_needs_the_sessions_thread_and_a_delayed_call_needs_a_callback()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        Exception? elsewhere = null;
        session.Invoke(() =>
        {
            var thread = new Thread(() => elsewhere = Record.Exception(() => EditorApplication.DelayCall(() => { })));
            thread.Start();
            thread.Join();
            Assert.Throws<ArgumentNullException>(() => EditorApplication.DelayCall(null!));
            EditorApplication.Update += null;
        });

        Assert.IsType<EditorBridgeUnavailableException>(elsewhere);
        Assert.Equal(0, session.Tick());
    }

    [Fact]
    public void Retirement_drops_the_update_handlers_and_the_delayed_calls()
    {
        var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        var (update, delayed) = Subscribe(session);

        session.Dispose();
        for (var attempt = 0; attempt < 10 && (update.IsAlive || delayed.IsAlive); attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }

        Assert.False(update.IsAlive);
        Assert.False(delayed.IsAlive);
        GC.KeepAlive(session);
    }

    // Only the handlers hold what they capture, so it lives as long as the
    // session keeps them.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (WeakReference Update, WeakReference Delayed) Subscribe(
        EditorPluginBootstrap.EditorPluginStartupSession session
    )
    {
        var update = new object();
        var delayed = new object();
        session.Invoke(() =>
        {
            EditorApplication.Update += () => GC.KeepAlive(update);
            EditorApplication.DelayCall(() => GC.KeepAlive(delayed));
        });
        return (new WeakReference(update), new WeakReference(delayed));
    }
}
