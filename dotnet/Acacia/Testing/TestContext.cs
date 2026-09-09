using Acacia.Engine;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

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
        Func<(float FrameDelta, float FixedDelta)>? runtimeClock = null)
    {
        ArgumentNullException.ThrowIfNull(resolveFixtureNode);
        ArgumentNullException.ThrowIfNull(clock);
        _clock = clock;
        _cancellationToken = cancellationToken;
        Fixture = new TestFixture(resolveFixtureNode, () => CancellationToken, RequireOwningThread);
        Wait = new TestWait(() => CancellationToken, RequireOwningThread);
        Input = new TestInput(Enqueue, () => Frame, runtimeClock ?? ScriptBridge.ReadRuntimeClock, Wait, RequireOwningThread);
        Logs = new TestLogs(Enqueue);
        Artifacts = new TestArtifacts(Enqueue);
        Snapshots = new TestSnapshots(Enqueue);
        UI = new TestUi(Enqueue);
    }

    public TestFixture Fixture { get; }
    public TestWait Wait { get; }
    public TestInput Input { get; }
    public TestLogs Logs { get; }
    public TestArtifacts Artifacts { get; }
    public TestSnapshots Snapshots { get; }
    public TestUi UI { get; }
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
        Enqueue(TestCommandJson.Create("observe", ("name", name),
            ("value", JsonSerializer.SerializeToElement(value, typeInfo))));

    internal IEnumerable<JsonElement> DrainCommands()
    {
        while (_commands.TryDequeue(out JsonElement command))
            yield return command;
    }

    private void Enqueue(JsonElement command)
    {
        CancellationToken.ThrowIfCancellationRequested();
        RequireOwningThread();
        _commands.Enqueue(command);
    }

    private void RequireOwningThread()
    {
        if (Environment.CurrentManagedThreadId != _ownerThreadId)
            throw new InvalidOperationException("Test runtime operations must be issued from an engine callback on the owning thread.");
    }
}

public sealed class TestFixture
{
    private readonly Func<string, Node> _resolve;
    private readonly Func<CancellationToken> _cancellationToken;
    private readonly Action _requireOwningThread;

    internal TestFixture(Func<string, Node> resolve, Func<CancellationToken> cancellationToken, Action requireOwningThread)
    {
        _resolve = resolve;
        _cancellationToken = cancellationToken;
        _requireOwningThread = requireOwningThread;
    }

    public Node Node(string alias)
    {
        _requireOwningThread();
        _cancellationToken().ThrowIfCancellationRequested();
        ArgumentException.ThrowIfNullOrWhiteSpace(alias);
        return _resolve(alias);
    }
}

public sealed class TestWait
{
    private readonly Func<CancellationToken> _cancellationToken;
    private readonly Action _requireOwningThread;

    internal TestWait(Func<CancellationToken> cancellationToken, Action requireOwningThread)
    {
        _cancellationToken = cancellationToken;
        _requireOwningThread = requireOwningThread;
    }

    public async Task Frames(int count)
    {
        _requireOwningThread();
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        CancellationToken cancellationToken = _cancellationToken();
        cancellationToken.ThrowIfCancellationRequested();
        for (int index = 0; index < count; index++)
        {
            await Engine.Acacia.NextFrame(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
        }
    }

    public async Task FixedTicks(int count)
    {
        _requireOwningThread();
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        CancellationToken cancellationToken = _cancellationToken();
        cancellationToken.ThrowIfCancellationRequested();
        for (int index = 0; index < count; index++)
        {
            await Engine.Acacia.NextFixedUpdate(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
        }
    }
}
