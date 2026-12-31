using System.Diagnostics.CodeAnalysis;
using System.Text.Json;

namespace Acacia.Testing;

/// What a test knows of the games beside it: the newest game of each name.
internal sealed class TestInstances
{
    private readonly Dictionary<string, TestInstanceState> _games = new(StringComparer.Ordinal);

    /// How many ends the test asked for.
    internal ulong StopsAsked { get; set; }

    /// How many of those ends the runner has told.
    internal ulong StopsTold { get; private set; }

    internal bool TryGet(string name, [NotNullWhen(true)] out TestInstanceState? state) =>
        _games.TryGetValue(name, out state);

    /// Takes note of a game the test starts. Refuses a name that a running one has.
    internal void Start(string name, TestInstanceRole role)
    {
        if (_games.TryGetValue(name, out TestInstanceState? game) && game.Running)
            throw new TestFailure($"The instance '{name}' is running; stop it before another one takes its name.");
        _games[name] = new TestInstanceState(role);
    }

    /// Takes what the runner told since the frame before.
    internal void Deliver(JsonElement events)
    {
        foreach (JsonElement item in events.EnumerateArray())
        {
            string kind = item.GetProperty("kind").GetString() ?? "";
            string name = item.GetProperty("name").GetString() ?? "";
            if (kind == "stopped")
            {
                StopsTold++;
                continue;
            }
            if (kind == "started")
            {
                TestInstanceRole role =
                    item.GetProperty("role").GetString() == "server"
                        ? TestInstanceRole.Server
                        : TestInstanceRole.Client;
                _games.TryAdd(name, new TestInstanceState(role));
                continue;
            }
            if (!_games.TryGetValue(name, out TestInstanceState? game))
                continue;
            if (kind == "published")
                game.LaunchValues[item.GetProperty("key").GetString() ?? ""] = item.GetProperty("value").GetString()
                    ?? "";
            else if (kind == "line")
                game.Logs.Add(item.GetProperty("text").GetString() ?? "");
            else
                throw new ArgumentException($"Unknown instance event '{kind}'.");
        }
    }
}
