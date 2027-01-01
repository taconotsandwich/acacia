using Acacia.Engine;
using Acacia.Testing;
using System.Runtime.CompilerServices;
using System.Text.Json.Serialization;
using Acacia.Engine.Input;
using EngineClock = Acacia.Engine.Acacia;

public sealed class ManagedCases
{
    private Node counter = null!;
    private Node transient = null!;
    private NodeId transientId;

    public ManagedCases()
    {
        QualificationMarkers.Write("fixture-ran.txt", "constructed");
    }

    [BeforeEach]
    public async Task Setup(TestContext test)
    {
        counter = test.Fixture.Node("Counter");
        transient = World.CreateNode("Transient", NodeDimension.General);
        transientId = transient.NodeId;
        int previous = GameplayCounter.Updates;
        // NextFrame resumes in EarlyUpdate, before this frame's gameplay Update.
        await EngineClock.NextFrame();
        await EngineClock.NextFrame();
        Expect.IsTrue(GameplayCounter.Updates > previous, "The test and gameplay script must share the loaded assembly and frame loop.");
        counter.Name = "Prepared";
    }

    [AcaciaTest(Fixture = "assets/worlds/counter.acacia", MaxFrames = 30, TimeoutMilliseconds = 120000, Tags = new[] { "managed", "smoke" })]
    [Covers("node.identity")]
    [Covers("async.next_frame")]
    public async Task RunsAgainstGameplay(TestContext test)
    {
        Expect.IsTrue(World.TryGetNode(counter.NodeId, out Node? resolved));
        Expect.Equal(counter, resolved);
        Expect.Equal("Prepared", resolved!.Name);
        Expect.IsTrue(test.Frame > 0);
        Expect.IsTrue(test.FixedTick > 0);
        Expect.Equal(Time.FrameCount, test.Frame);
        Expect.Equal(Time.FixedTickCount, test.FixedTick);
        Expect.Equal(1, GameplayCounter.AwakeCalls);
        var events = test.WatchEvents<GameplayPulse>();
        test.Input.BeginRecord();
        test.Input.PressMouse(MouseButton.Left);
        await EngineClock.NextFrame();
        Expect.IsTrue(Mouse.Current.IsPressed(MouseButton.Left));
        test.Input.ReleaseMouse(MouseButton.Left);
        await EngineClock.NextFrame();
        Expect.IsFalse(Mouse.Current.IsPressed(MouseButton.Left));
        var recording = test.Input.EndRecord();
        test.Artifacts.AttachText("input.json", recording.ToJson());
        int pressedUpdates = GameplayCounter.PressedUpdates;
        await test.Input.Replay(InputRecording.FromJson(recording.ToJson()));
        Expect.IsTrue(
            GameplayCounter.PressedUpdates > pressedUpdates,
            "Ordinary gameplay must observe replayed input."
        );
        Expect.IsFalse(Mouse.Current.IsPressed(MouseButton.Left));
        int previous = GameplayCounter.Updates;
        await test.Wait.Frames(2);
        Expect.IsTrue(GameplayCounter.Updates >= previous + 2);
        Expect.IsTrue(events.Count >= 2);
        Expect.Equal(GameplayCounter.Updates, events.Values[^1].Updates);
        Expect.Equal(test.Frame, events.Entries[^1].Frame);
        test.Observe("gameplay_events", events.Count);
        test.Observe("awake_calls", GameplayCounter.AwakeCalls);
        test.Snapshots.Match("node-map", new Dictionary<string, object?> { ["Name"] = counter.Name, ["Alive"] = counter.IsAlive });
        test.Snapshots.Match("node-typed", new SelectedCounter(counter.Name, counter.IsAlive), FixtureJsonContext.Default.SelectedCounter);
        test.Observe("gameplay_updates", GameplayCounter.Updates);
        Expect.Throws<NullReferenceException>(() => LengthOf(null!));
        test.Logs.Expect("the managed case logged this error");
        Debug.LogError("the managed case logged this error");
        test.Artifacts.AttachText("body.txt", "gameplay and node APIs verified");
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static int LengthOf(string text) => text.Length;

    [AcaciaTest(Fixture = "assets/worlds/counter.acacia", MaxFrames = 30, TimeoutMilliseconds = 120000, Tags = new[] { "managed", "failure" })]
    public async Task ReportsFailureAfterAwait(TestContext test)
    {
        await EngineClock.NextFrame();
        Expect.Equal(42, 41, "Expected managed assertion after a real engine frame.");
    }

    [AfterEach]
    public async Task Teardown(TestContext test)
    {
        await test.Wait.Frames(1);
        transient.Destroy();
        await test.Wait.Frames(2);
        Expect.IsFalse(World.TryGetNode(transientId, out _));
        test.Artifacts.AttachText("teardown.txt", "completed");
        test.Observe("teardown_completed", true);
    }
}

public sealed record SelectedCounter(string Name, bool Alive);

[JsonSerializable(typeof(SelectedCounter))]
internal partial class FixtureJsonContext : JsonSerializerContext;
