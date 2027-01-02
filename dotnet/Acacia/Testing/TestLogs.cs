using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestLogs
{
    private readonly Action<JsonElement> _enqueue;

    internal TestLogs(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public void Expect(string message, int count = 1)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        _enqueue(TestCommandJson.Create("expect_log", ("message", message), ("count", count)));
    }
}
