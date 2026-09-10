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
        return new(_enqueue, canvasAlias, authoredId);
    }
}

public sealed class TestUiElement
{
    private readonly Action<JsonElement> _enqueue;
    private readonly string _canvas;
    private readonly string _element;
    internal TestUiElement(Action<JsonElement> enqueue, string canvas, string element) =>
        (_enqueue, _canvas, _element) = (enqueue, canvas, element);

    public void Click([CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send("click", null, file, line);
    public void ExpectText(string value, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send("expect_text", value, file, line);
    public void ExpectVisible(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send("expect_visible", value, file, line);
    public void ExpectEnabled(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send("expect_enabled", value, file, line);
    public void ExpectChecked(bool value = true, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) => Send("expect_checked", value, file, line);

    private void Send(string kind, object? value, string file, int line)
    {
        var action = new Dictionary<string, object?> { ["kind"] = kind };
        if (kind != "click") action["value"] = value;
        _enqueue(TestCommandJson.Create("ui", ("canvas", _canvas), ("element", _element), ("action", action),
            ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })));
    }
}
