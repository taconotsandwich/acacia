using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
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

        Assert.Equal(1, session.Tick().Ran);
        Assert.Equal(new[] { "delayed", "update" }, calls);
        Assert.Equal(1, session.Tick().Ran);
        Assert.Equal(new[] { "delayed", "update", "next", "update" }, calls);

        session.Invoke(() => EditorApplication.Update -= Update);
        Assert.Equal(0, session.Tick().Ran);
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

        Assert.Equal(2, session.Tick().Ran);
        Assert.Equal(new[] { "delayed", "update" }, calls);
        Assert.Equal(0, session.Tick().Ran);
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
        Assert.Equal(0, session.Tick().Ran);
    }

    [Fact]
    public void A_tick_says_whether_an_update_handler_is_added_and_posted_work_is_still_due()
    {
        var context = new EditorSessionContext();
        var ran = 0;
        void Update() => ran++;
        void Post(int count)
        {
            for (var item = 0; item < count; item++)
                context.Post(_ => ran++, null);
        }
        Assert.Equal(new EditorSessionContext.SessionTick(0, false, false), context.Tick());

        context.AddUpdate(Update);
        Assert.Equal(new EditorSessionContext.SessionTick(0, true, false), context.Tick());
        context.RemoveUpdate(Update);
        Assert.Equal(new EditorSessionContext.SessionTick(0, false, false), context.Tick());

        // One tick runs 64 posted items: the rest is still due after it.
        Post(64);
        Assert.Equal(new EditorSessionContext.SessionTick(64, false, false), context.Tick());
        Post(100);
        Assert.Equal(new EditorSessionContext.SessionTick(64, false, true), context.Tick());
        Assert.Equal(new EditorSessionContext.SessionTick(36, false, false), context.Tick());
        Assert.Equal(165, ran);

        context.AddUpdate(Update);
        Assert.True(context.Tick().UpdatesSubscribed);
        context.Close();
        Assert.Equal(new EditorSessionContext.SessionTick(0, false, false), context.Tick());
    }

    private static readonly List<ulong> Woken = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Wake(ulong session)
    {
        lock (Woken)
            Woken.Add(session);
    }

    [Fact]
    public unsafe void A_context_wakes_its_host_for_each_item_queued_for_the_next_tick_and_for_nothing_else()
    {
        const ulong Session = 7101;
        var context = new EditorSessionContext(&Wake, Session);
        void Update() { }
        int Wakes()
        {
            lock (Woken)
                return Woken.Count(session => session == Session);
        }

        context.Post(_ => { }, null);
        Assert.Equal(1, Wakes());
        context.Delay(() => { });
        Assert.Equal(2, Wakes());
        context.AddUpdate(Update);
        Assert.Equal(3, Wakes());

        // Work that runs at once, or that no tick runs, asks for no tick.
        context.Send(_ => { }, null);
        context.RemoveUpdate(Update);
        context.Track(Task.CompletedTask, "a callback");
        context.Tick();
        Assert.Equal(3, Wakes());

        // What an await resumes on another thread is posted from there.
        var elsewhere = new Thread(() => context.Post(_ => { }, null));
        elsewhere.Start();
        elsewhere.Join();
        Assert.Equal(4, Wakes());

        context.Close();
        context.Post(_ => { }, null);
        context.Delay(() => { });
        context.AddUpdate(Update);
        Assert.Equal(4, Wakes());
    }

    [Fact]
    public void A_context_no_host_bound_a_wake_for_queues_work_all_the_same()
    {
        var context = new EditorSessionContext();
        var ran = 0;

        context.Post(_ => ran++, null);
        context.Delay(() => ran++);
        context.AddUpdate(() => ran++);

        Assert.Equal(new EditorSessionContext.SessionTick(2, true, false), context.Tick());
        Assert.Equal(3, ran);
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
