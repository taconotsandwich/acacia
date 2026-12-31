using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Text.Json;

namespace Acacia.Testing;

/// <summary>
/// A game beside a test: one the test started with <see cref="TestContext.SpawnInstance"/>, or one of
/// its play plan. It is a whole process, so the test reaches it through the launch values it publishes
/// and the lines it prints. A handle names its game: after the game was stopped and another one took
/// the name, the handle tells of that one.
/// </summary>
public sealed class TestInstance
{
    private readonly TestInstances _instances;
    private readonly Action<JsonElement> _enqueue;
    private readonly TestWait _wait;

    internal TestInstance(string name, TestInstances instances, Action<JsonElement> enqueue, TestWait wait)
    {
        Name = name;
        _instances = instances;
        _enqueue = enqueue;
        _wait = wait;
    }

    public string Name { get; }
    public TestInstanceRole Role => State.Role;

    /// <summary>The lines the game printed so far, and those its runner said about it.</summary>
    public IReadOnlyList<string> Logs => [.. State.Logs];

    /// <summary>The value the game published for <paramref name="key"/>, if it has published one.</summary>
    public bool TryGetLaunchValue(string key, [MaybeNullWhen(false)] out string value) =>
        State.LaunchValues.TryGetValue(key, out value);

    /// <summary>
    /// Waits until the game has published <paramref name="key"/>, such as the address a server bound,
    /// and returns the value. No frame runs until then. A game that has not published it within
    /// <paramref name="timeout"/>, or ends first, fails the test.
    /// </summary>
    public async Task<string> WaitLaunchValue(
        string key,
        TimeSpan timeout,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentOutOfRangeException.ThrowIfLessThan(timeout, TimeSpan.Zero);
        if (!State.LaunchValues.ContainsKey(key))
            _enqueue(
                TestCommandJson.Create(
                    "await_launch_value",
                    ("name", Name),
                    ("key", key),
                    ("timeout_ms", (ulong)timeout.TotalMilliseconds),
                    ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })
                )
            );
        string? value;
        while (!State.LaunchValues.TryGetValue(key, out value))
            await _wait.Frames(1);
        return value;
    }

    /// <summary>
    /// Ends the game and waits until it is gone. Its name is free at once, so another game can be
    /// started with it before this is awaited, which is how a client leaves and joins again. A game
    /// that is not running is left alone.
    /// </summary>
    public async Task Stop()
    {
        TestInstanceState state = State;
        if (!state.Running)
            return;
        _enqueue(TestCommandJson.Create("stop_instance", ("name", Name)));
        state.Running = false;
        ulong asked = ++_instances.StopsAsked;
        while (_instances.StopsTold < asked)
            await _wait.Frames(1);
    }

    private TestInstanceState State =>
        _instances.TryGet(Name, out TestInstanceState? state)
            ? state
            : throw new InvalidOperationException($"The test knows no instance named '{Name}'.");
}
