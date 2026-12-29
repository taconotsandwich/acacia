using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using Acacia.Editor.Diagnostics;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorEventsTests
{
    internal const string Gate = "acacia.tests.editor-events";
    private const string UndoChanged = """{"kind":"undoChanged"}""";

    private static readonly string[] Paths = { typeof(EventSubscriber).Assembly.Location };

    [Fact]
    public void Handlers_run_in_the_order_they_subscribed()
    {
        var heard = Listen();
        try
        {
            using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);

            session.RaiseEvent(UndoChanged);
            session.RaiseEvent("""{"kind":"playModeChanged","state":"Playing"}""");

            Assert.Equal(
                new[] { "subscribed in load 0", "first in load 0", "second in load 0", "play mode Playing in load 0" },
                heard.Lines
            );
        }
        finally
        {
            StopListening();
        }
    }

    [Theory]
    [InlineData("2")]
    [InlineData(" Playing")]
    [InlineData("Edit, Playing")]
    public void A_play_mode_state_must_be_a_member_name(string state)
    {
        var events = new ManagedEditorEventHost();

        var error = Assert.ThrowsAny<FormatException>(() =>
            events.Raise($$"""{"kind":"playModeChanged","state":"{{state}}"}""")
        );
        Assert.Equal($"Field 'state': '{state}' is not a PlayModeState member.", error.Message);
    }

    [Theory]
    [InlineData("1")]
    [InlineData("\"1\"")]
    [InlineData("\"Warning, Error\"")]
    public void A_console_entry_level_must_be_a_member_name(string level)
    {
        var events = new ManagedEditorEventHost();

        Assert.ThrowsAny<System.Text.Json.JsonException>(() => events.Raise(ConsoleEntry(level)));
    }

    [Theory]
    [InlineData("\"Warning\"")]
    [InlineData("\"warning\"")]
    public void A_console_entry_level_reads_by_the_serializer_rule(string level)
    {
        var events = new ManagedEditorEventHost();
        ConsoleLogLevel? heard = null;
        Action<ConsoleLogEntry> handler = entry => heard = entry.Level;
        events.Subscribe(EditorEventKind.ConsoleEntryReceived, handler);

        events.Raise(ConsoleEntry(level));

        Assert.Equal(ConsoleLogLevel.Warning, heard);
    }

    private static string ConsoleEntry(string level) =>
        """{"kind":"consoleEntryReceived","entry":{"id":7,"timestamp":"2026-10-20"""
        + $$$"""T00:00:00Z","frame":9,"level":{{{level}}},"category":"Tests","message":"he"""
        + """llo","source":"fixture","stackTrace":null}}""";

    [Fact]
    public void A_reload_drops_the_old_handlers_before_the_old_code_unloads()
    {
        var heard = Listen();
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            Assert.Equal(3, first.Events.Count);
            int? atUnload = null;
            heard.Load(0).Unloading += _ => atUnload = first.Events.Count;

            next = EditorPluginBootstrap.ReloadForTesting(first, Paths);
            heard.Lines.Clear();
            next.RaiseEvent(UndoChanged);

            Assert.Equal(0, atUnload);
            Assert.Equal(new[] { "first in load 1", "second in load 1" }, heard.Lines);
            Assert.Throws<ObjectDisposedException>(() => first.RaiseEvent(UndoChanged));
        }
        finally
        {
            next?.Dispose();
            first.Dispose();
            StopListening();
        }
    }

    [Fact]
    public void A_reload_lets_the_old_editor_code_unload()
    {
        Listen();
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            (next, var old) = SubscribeThenReload();

            for (int attempt = 0; attempt < 10 && old.IsAlive; attempt++)
            {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
            }

            Assert.False(old.IsAlive);
        }
        finally
        {
            next?.Dispose();
            StopListening();
        }
    }

    [Fact]
    public void A_closed_session_refuses_new_handlers()
    {
        var events = new ManagedEditorEventHost();
        events.Close();
        Action handler = () => { };

        var error = Assert.Throws<InvalidOperationException>(() =>
            events.Subscribe(EditorEventKind.UndoChanged, handler)
        );

        Assert.Contains("has unloaded", error.Message);
        Assert.Equal(0, events.Count);
    }

    [Fact]
    public void A_handler_must_match_its_event()
    {
        var events = new ManagedEditorEventHost();
        Action handler = () => { };

        var error = Assert.Throws<ArgumentException>(() => events.Subscribe(EditorEventKind.WorldChanged, handler));

        Assert.Contains("WorldChanged handler must be", error.Message);
        Assert.Equal(0, events.Count);
    }

    [Fact]
    public void Unsubscribing_removes_the_latest_equal_handler_only()
    {
        var events = new ManagedEditorEventHost();
        var heard = 0;
        Action handler = () => heard++;
        events.Subscribe(EditorEventKind.UndoChanged, handler);
        events.Subscribe(EditorEventKind.UndoChanged, handler);

        events.Unsubscribe(EditorEventKind.UndoChanged, handler);
        events.Unsubscribe(EditorEventKind.HierarchyChanged, handler);

        Assert.Equal(1, events.Count);
        events.Raise("""{"kind":"undoChanged"}""");
        Assert.Equal(1, heard);
    }

    [Fact]
    public void Subscription_mask_tracks_subscribe_unsubscribe_and_close()
    {
        var notifications = new List<uint>();
        ManagedEditorEventHost? events = null;
        events = new ManagedEditorEventHost(onSubscriptionsChanged: () => notifications.Add(events!.SubscriptionMask));
        Assert.Equal(0u, events.SubscriptionMask);

        Action<ConsoleLogEntry> first = _ => { };
        Action<ConsoleLogEntry> second = _ => { };
        Action<ProfilerFrame> profiler = _ => { };
        var consoleBit = ManagedEditorEventHost.KindBit(EditorEventKind.ConsoleEntryReceived);
        var profilerBit = ManagedEditorEventHost.KindBit(EditorEventKind.ProfilerFrameReceived);

        events.Subscribe(EditorEventKind.ConsoleEntryReceived, first);
        events.Subscribe(EditorEventKind.ConsoleEntryReceived, second);
        events.Subscribe(EditorEventKind.ProfilerFrameReceived, profiler);
        Assert.Equal(consoleBit | profilerBit, events.SubscriptionMask);

        events.Unsubscribe(EditorEventKind.ConsoleEntryReceived, first);
        Assert.Equal(consoleBit | profilerBit, events.SubscriptionMask);

        events.Unsubscribe(EditorEventKind.ConsoleEntryReceived, second);
        Assert.Equal(profilerBit, events.SubscriptionMask);

        events.Close();
        Assert.Equal(0u, events.SubscriptionMask);
        Assert.Equal(new[] { consoleBit, consoleBit | profilerBit, profilerBit, 0u }, notifications);
    }

    [Fact]
    public void Event_kind_bits_are_unique_single_bits_for_every_kind()
    {
        uint combined = 0u;
        foreach (var kind in Enum.GetValues<EditorEventKind>())
        {
            uint bit = ManagedEditorEventHost.KindBit(kind);
            Assert.NotEqual(0u, bit);
            Assert.Equal(0u, bit & (bit - 1u));
            Assert.Equal(0u, combined & bit);
            combined |= bit;
        }
    }

    // The old session is dropped, as a reload drops it, and only a weak
    // reference to the load context it ran the subscriber in comes back.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (EditorPluginBootstrap.EditorPluginStartupSession Next, WeakReference Old) SubscribeThenReload()
    {
        var heard = (Heard)AppDomain.CurrentDomain.GetData(Gate + ".heard")!;
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        var next = EditorPluginBootstrap.ReloadForTesting(first, Paths);
        next.RaiseEvent(UndoChanged);
        return (next, new WeakReference(heard.Load(0)));
    }

    private static Heard Listen()
    {
        var heard = new Heard();
        AppDomain.CurrentDomain.SetData(
            Gate,
            (Environment.CurrentManagedThreadId, (Action<string, AssemblyLoadContext>)heard.Hear)
        );
        AppDomain.CurrentDomain.SetData(Gate + ".heard", heard);
        return heard;
    }

    private static void StopListening()
    {
        AppDomain.CurrentDomain.SetData(Gate, null);
        AppDomain.CurrentDomain.SetData(Gate + ".heard", null);
    }

    /// <summary>
    /// What the subscriber copies heard, by the load they ran in. It holds
    /// the load contexts weakly, so it never keeps one alive.
    /// </summary>
    private sealed class Heard
    {
        private readonly List<WeakReference> _loads = new();

        public List<string> Lines { get; } = new();

        public void Hear(string line, AssemblyLoadContext load)
        {
            var index = _loads.FindIndex(known => ReferenceEquals(known.Target, load));
            if (index < 0)
            {
                _loads.Add(new WeakReference(load));
                index = _loads.Count - 1;
            }

            Lines.Add($"{line} in load {index}");
        }

        public AssemblyLoadContext Load(int index) => (AssemblyLoadContext)_loads[index].Target!;
    }
}
