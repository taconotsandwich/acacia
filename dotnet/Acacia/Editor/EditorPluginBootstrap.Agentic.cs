using System.Runtime.InteropServices;
using System.Text.Json;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static GCHandle _agenticResult;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeStartupAgentic))]
    public static unsafe int InvokeStartupAgentic(byte* request, int length, byte** output, int* outputLength)
    {
        object? result = null;
        var code = WithStartupSession(request, length, (session, json) => result = session.InvokeAgentic(json));
        if (code == 0)
            PinJson(ref _agenticResult, result, output, outputLength);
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
                var operation = root.GetProperty("operation").GetString()
                    ?? throw new JsonException("Missing operation");
                if (operation == "agenticList")
                {
                    result = Agentic.List();
                    return;
                }
                if (operation is not ("agenticStart" or "agenticPoll" or "agenticCancel" or "agenticAbandon"))
                    throw new JsonException("Unknown agentic provider operation");
                result = Agentic.Call(operation, root.GetProperty("arguments"));
            });
            return result!;
        }
    }
}
