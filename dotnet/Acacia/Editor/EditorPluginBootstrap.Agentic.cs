using System.Runtime.InteropServices;
using System.Text.Json;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic] private static GCHandle agenticResult;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeStartupAgentic))]
    public static unsafe int InvokeStartupAgentic(byte* request, int length, byte** output, int* outputLength)
    {
        object? result = null;
        var code = WithStartupSession(request, length, (session, json) => result = session.InvokeAgentic(json));
        if (code == 0) PinJson(ref agenticResult, result, output, outputLength);
        return code;
    }

    internal sealed partial class EditorPluginStartupSession
    {
        internal Agentic.AgenticTools Agentic { get; private set; } = new(Array.Empty<Agentic.AgenticToolEntry>());

        internal object InvokeAgentic(string json)
        {
            object? result = null;
            Invoke(() =>
            {
                using var document = JsonDocument.Parse(json);
                var root = document.RootElement;
                var operation = root.GetProperty("operation").GetString() ?? throw new JsonException("Missing operation");
                if (operation == "agenticList") { result = Agentic.List(); return; }
                if (operation != "agenticRun") throw new JsonException("Unknown agentic provider operation");
                var call = root.GetProperty("arguments");
                var name = call.GetProperty("operation").GetString() ?? throw new JsonException("Missing tool name");
                var arguments = call.TryGetProperty("args", out var value) ? value : JsonSerializer.SerializeToElement(new { });
                result = Agentic.Run(name, arguments);
            });
            return result!;
        }
    }
}
