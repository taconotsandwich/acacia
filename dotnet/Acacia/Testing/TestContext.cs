using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine;
using Acacia.Engine.Input;

namespace Acacia.Testing;

public sealed class TestContext
{
    private readonly Func<(ulong Frame, ulong FixedTick)> _clock;
    private readonly int _ownerThreadId = Environment.CurrentManagedThreadId;
    private readonly CancellationToken _cancellationToken;
    private bool _tearingDown;
    private readonly Queue<JsonElement> _commands = new();
    private readonly List<ITestEventProbe> _eventProbes = [];
    private bool _eventCaptureStopped;

    public TestContext(
        Func<string, Node> resolveFixtureNode,
        Func<(ulong Frame, ulong FixedTick)> clock,
        CancellationToken cancellationToken = default,
        Func<(float FrameDelta, float FixedDelta)>? runtimeClock = null
    )
    {
        ArgumentNullException.ThrowIfNull(resolveFixtureNode);
        ArgumentNullException.ThrowIfNull(clock);
        _clock = clock;
        _cancellationToken = cancellationToken;
        Fixture = new TestFixture(resolveFixtureNode, () => CancellationToken, RequireOwningThread);
        Wait = new TestWait(() => CancellationToken, RequireOwningThread);
        Input = new TestInput(
            Enqueue,
            () => Frame,
            runtimeClock ?? ScriptBridge.ReadRuntimeClock,
            Wait,
            RequireOwningThread
        );
        Logs = new TestLogs(Enqueue);
        Artifacts = new TestArtifacts(Enqueue);
        Snapshots = new TestSnapshots(Enqueue);
        UI = new TestUI(Enqueue);
    }

    public TestFixture Fixture { get; }
    public TestWait Wait { get; }
    public TestInput Input { get; }
    public TestLogs Logs { get; }
    public TestArtifacts Artifacts { get; }
    public TestSnapshots Snapshots { get; }
    public TestUI UI { get; }
    public CancellationToken CancellationToken => _tearingDown ? default : _cancellationToken;
    public ulong Frame => _clock().Frame;
    public ulong FixedTick => _clock().FixedTick;

    internal void BeginTeardown() => _tearingDown = true;

    internal bool CancellationRequested => _cancellationToken.IsCancellationRequested;

    public EventProbe<T> WatchEvents<T>()
    {
        RequireOwningThread();
        CancellationToken.ThrowIfCancellationRequested();
        if (_eventCaptureStopped)
            throw new InvalidOperationException("The test case has completed event capture.");
        var probe = new EventProbe<T>(_clock, RequireOwningThread);
        ((ITestEventProbe)probe).Capture();
        _eventProbes.Add(probe);
        return probe;
    }

    internal void CaptureEvents()
    {
        Input.CaptureClock();
        foreach (ITestEventProbe probe in _eventProbes)
            probe.Capture();
    }

    internal void StopEventCapture()
    {
        CaptureEvents();
        foreach (ITestEventProbe probe in _eventProbes)
            probe.Dispose();
        _eventProbes.Clear();
        _eventCaptureStopped = true;
    }

    public void Observe<T>(string name, T value) =>
        Enqueue(TestCommandJson.Create("observe", ("name", name), ("value", value)));

    public void Observe<T>(string name, T value, JsonTypeInfo<T> typeInfo) =>
        Enqueue(
            TestCommandJson.Create(
                "observe",
                ("name", name),
                ("value", JsonSerializer.SerializeToElement(value, typeInfo))
            )
        );

    internal IEnumerable<JsonElement> DrainCommands()
    {
        while (_commands.TryDequeue(out JsonElement command))
            yield return command;
    }

    internal void Enqueue(JsonElement command)
    {
        CancellationToken.ThrowIfCancellationRequested();
        RequireOwningThread();
        _commands.Enqueue(command);
    }

    private void RequireOwningThread()
    {
        if (Environment.CurrentManagedThreadId != _ownerThreadId)
            throw new InvalidOperationException(
                "Test runtime operations must be issued from an engine callback on the owning thread."
            );
    }
}
