using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestArtifacts
{
    private readonly Action<JsonElement> _enqueue;

    internal TestArtifacts(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public void AttachText(string name, string text) =>
        _enqueue(TestCommandJson.Create("attach_text", ("name", name), ("text", text)));

    public void AttachFile(string name, string path) =>
        _enqueue(TestCommandJson.Create("attach_file", ("name", name), ("path", path)));
}
