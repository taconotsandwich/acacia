using System.Runtime.CompilerServices;
using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestUIWindow
{
    private readonly Action<JsonElement> _enqueue;
    private readonly object _window;

    internal TestUIWindow(Action<JsonElement> enqueue, object window) => (_enqueue, _window) = (enqueue, window);

    public TestUIElement Find(string authoredId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        return new(
            _enqueue,
            new()
            {
                ["scope"] = "window",
                ["window"] = _window,
                ["element"] = authoredId,
            }
        );
    }

    public void Focus(bool focused = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "focus", ["focused"] = focused }, file, line);

    public void Resize(int width, int height, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(width);
        ArgumentOutOfRangeException.ThrowIfNegative(height);
        Send(
            new()
            {
                ["kind"] = "resize",
                ["width"] = width,
                ["height"] = height,
            },
            file,
            line
        );
    }

    public void Close([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "close" }, file, line);

    public void ExpectOpen(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "expect_open", ["value"] = value }, file, line);

    private void Send(Dictionary<string, object?> action, string file, int line) =>
        _enqueue(
            TestCommandJson.Create(
                "window",
                ("window", _window),
                ("action", action),
                ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })
            )
        );
}
