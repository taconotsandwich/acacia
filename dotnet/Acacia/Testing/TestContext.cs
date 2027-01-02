using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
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
    private readonly TestInstances _instances = new();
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

    /// <summary>
    /// Starts a game of the project beside the test's own, as a process of its own that ends with the
    /// test. The runner starts it before the next frame; a server tells the address it bound through
    /// <see cref="TestInstance.WaitLaunchValue"/>. A name that a running game of the test has is
    /// refused here, and the runner fails a test that starts more games at one time than
    /// <see cref="TestOptions.MaxInstances"/> allows.
    /// </summary>
    public TestInstance SpawnInstance(
        TestInstanceSpec spec,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        ArgumentNullException.ThrowIfNull(spec);
        if (!Enum.IsDefined(spec.Role) || !Enum.IsDefined(spec.Presentation))
            throw new ArgumentOutOfRangeException(nameof(spec), "Unknown instance role or presentation.");
        CancellationToken.ThrowIfCancellationRequested();
        RequireOwningThread();
        JsonElement command = TestCommandJson.Create(
            "spawn_instance",
            (
                "spec",
                new Dictionary<string, object?>
                {
                    ["name"] = spec.Name,
                    ["role"] = spec.Role == TestInstanceRole.Server ? "server" : "client",
                    ["fixture"] = spec.Fixture,
                    ["launch_values"] = new Dictionary<string, string>(spec.LaunchValues),
                    ["presentation"] = spec.Presentation.ToString().ToLowerInvariant(),
                }
            ),
            ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })
        );
        _instances.Start(spec.Name, spec.Role);
        Enqueue(command);
        return new TestInstance(spec.Name, _instances, Enqueue, Wait);
    }

    /// <summary>
    /// The game <paramref name="name"/> beside the test: one it started, or one of its play plan.
    /// </summary>
    public bool TryGetInstance(string name, [NotNullWhen(true)] out TestInstance? instance)
    {
        instance = _instances.TryGet(name, out _) ? new TestInstance(name, _instances, Enqueue, Wait) : null;
        return instance is not null;
    }

    internal void DeliverInstances(JsonElement events) => _instances.Deliver(events);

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
