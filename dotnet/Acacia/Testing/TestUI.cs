using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestUI
{
    private readonly Action<JsonElement> _enqueue;

    internal TestUI(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public TestUIElement Find(string canvasAlias, string authoredId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(canvasAlias);
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        return new(
            _enqueue,
            new()
            {
                ["scope"] = "fixture",
                ["canvas"] = canvasAlias,
                ["element"] = authoredId,
            }
        );
    }

    public TestUIWindow Window(ulong id) => new(_enqueue, id);

    public TestUIWindow Window(string title)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(title);
        return new(_enqueue, title);
    }
}
