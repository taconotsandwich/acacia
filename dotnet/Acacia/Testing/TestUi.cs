using System.Runtime.CompilerServices;
using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestUi
{
    private readonly Action<JsonElement> _enqueue;
    internal TestUi(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public TestUiElement Find(string canvasAlias, string authoredId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(canvasAlias);
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        return new(_enqueue, new() { ["scope"] = "fixture", ["canvas"] = canvasAlias, ["element"] = authoredId });
    }

    public TestUiWindow Window(ulong id) => new(_enqueue, id);
    public TestUiWindow Window(string title)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(title);
        return new(_enqueue, title);
    }
}

public sealed class TestUiWindow
{
    private readonly Action<JsonElement> _enqueue;
    private readonly object _window;
    internal TestUiWindow(Action<JsonElement> enqueue, object window) => (_enqueue, _window) = (enqueue, window);

    public TestUiElement Find(string authoredId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        return new(_enqueue, new() { ["scope"] = "window", ["window"] = _window, ["element"] = authoredId });
    }

    public void Focus(bool focused = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "focus", ["focused"] = focused }, file, line);
    public void Resize(uint width, uint height, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "resize", ["width"] = width, ["height"] = height }, file, line);
    public void Close([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "close" }, file, line);
    public void ExpectOpen(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "expect_open", ["value"] = value }, file, line);

    private void Send(Dictionary<string, object?> action, string file, int line) =>
        _enqueue(TestCommandJson.Create("window", ("window", _window), ("action", action),
            ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })));
}

public sealed class TestUiElement
{
    private readonly Action<JsonElement> _enqueue;
    private readonly Dictionary<string, object?> _target;
    internal TestUiElement(Action<JsonElement> enqueue, Dictionary<string, object?> target) =>
        (_enqueue, _target) = (enqueue, target);

    public TestUiElement Item(string key, string authoredId) => ItemTarget(key, authoredId);
    public TestUiElement Item(long key, string authoredId) => ItemTarget(key, authoredId);
    private TestUiElement ItemTarget(object key, string authoredId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        return new(_enqueue, new(_target) { ["item"] = new Dictionary<string, object?> { ["key"] = key, ["element"] = authoredId } });
    }

    public void Click([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send(new() { ["kind"] = "click" }, file, line);
    public void PointerDown([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send(new() { ["kind"] = "pointer_down" }, file, line);
    public void PointerUp([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send(new() { ["kind"] = "pointer_up" }, file, line);
    public void MovePointer([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send(new() { ["kind"] = "move_pointer" }, file, line);
    public void TypeText(string text, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "type_text", ["text"] = text }, file, line);
    public void Key(string key, bool pressed, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "key", ["key"] = key, ["pressed"] = pressed }, file, line);
    public void Scroll(float x, float y, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Send(new() { ["kind"] = "scroll", ["x"] = x, ["y"] = y }, file, line);
    public void ExpectText(string value, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Expect("expect_text", value, file, line);
    public void ExpectVisible(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Expect("expect_visible", value, file, line);
    public void ExpectEnabled(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Expect("expect_enabled", value, file, line);
    public void ExpectChecked(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Expect("expect_checked", value, file, line);

    private void Expect(string kind, object? value, string file, int line) =>
        Send(new() { ["kind"] = kind, ["value"] = value }, file, line);
    private void Send(Dictionary<string, object?> action, string file, int line) =>
        _enqueue(TestCommandJson.Create("ui", ("target", _target), ("action", action),
            ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })));
}
