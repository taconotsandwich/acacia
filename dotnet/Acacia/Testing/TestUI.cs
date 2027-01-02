using System.Text.Json;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
using Acacia.Engine.Window;
#endif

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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    public TestUIWindow Window(WindowId id) => new(_enqueue, id.Value);
#endif

    public TestUIWindow Window(string title)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(title);
        return new(_enqueue, title);
    }
}
