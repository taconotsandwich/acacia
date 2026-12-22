using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Routes;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static GCHandle _routeResult;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeStartupRoutes))]
    public static unsafe int InvokeStartupRoutes(byte* request, int length, byte** output, int* outputLength)
    {
        object? result = null;
        var code = WithStartupSession(request, length, (session, json) => result = session.InvokeRoutes(json));
        if (code == 0)
            PinJson(ref _routeResult, result, output, outputLength);
        return code;
    }

    internal sealed partial class EditorPluginStartupSession
    {
        internal RouteRegistry Routes { get; private set; } = new(Array.Empty<RouteEntry>());

        internal object InvokeRoutes(string json)
        {
            object? result = null;
            Invoke(() =>
            {
                using var document = JsonDocument.Parse(json);
                var root = document.RootElement;
                var operation = root.GetProperty("operation").GetString()
                    ?? throw new JsonException("Missing operation");
                if (operation == "routeList")
                {
                    result = Routes.List();
                    return;
                }
                if (operation is not ("routeStart" or "routePoll" or "routeCancel" or "routeAbandon"))
                    throw new JsonException("Unknown route provider operation");
                result = Routes.Call(operation, root.GetProperty("arguments"));
            });
            return result!;
        }
    }
}
