using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestLogs
{
    private readonly Action<JsonElement> _enqueue;

    internal TestLogs(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public void Expect(string message, uint count = 1) =>
        _enqueue(TestCommandJson.Create("expect_log", ("message", message), ("count", count)));
}
