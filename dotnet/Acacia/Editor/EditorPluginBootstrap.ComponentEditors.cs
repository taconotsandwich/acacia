using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Inspection;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? componentEditorReply;

    private static GCHandle componentEditorSectionsHandle;

    /// <summary>
    /// Run one <see cref="ComponentEditor{T}"/> hook of the committed session.
    /// <paramref name="request"/> is the hook request as JSON; the reply JSON
    /// is copied to <paramref name="output"/> when it fits. Returns the reply's
    /// length, so a caller whose buffer was short calls again with a null
    /// request and a buffer that long; -1 when no reply is waiting, and -2
    /// when the hook failed, keeping the error for <c>ReadStartupError</c>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeComponentEditor))]
    public static unsafe int InvokeComponentEditor(byte* request, int requestLength, byte* output, int capacity)
    {
        try
        {
            startupError = null;
            if (request is not null)
            {
                componentEditorReply = null;
                var hook = JsonSerializer.Deserialize<ComponentEditorRequest>(
                    DecodeString(request, requestLength),
                    JsonOptions
                ) ?? throw new ArgumentException("The component editor request was empty.");
                componentEditorReply = JsonSerializer.SerializeToUtf8Bytes(RunComponentEditor(hook), JsonOptions);
            }

            var bytes = componentEditorReply;
            if (bytes is null)
            {
                return -1;
            }

            if (output is null || capacity < bytes.Length)
            {
                return bytes.Length;
            }

            bytes.CopyTo(new Span<byte>(output, capacity));
            componentEditorReply = null;
            return bytes.Length;
        }
        catch (Exception error)
        {
            componentEditorReply = null;
            startupError = Encoding.UTF8.GetBytes(error.ToString());
            Console.Error.WriteLine("Acacia component editor failed: " + error);
            return -2;
        }
    }

    /// <summary>
    /// Show the Inspector's sections for component types with an editor, a
    /// JSON array, and write what each shows as a JSON array. The buffer stays
    /// pinned for the native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ShowStartupComponentEditorSections))]
    public static unsafe int ShowStartupComponentEditorSections(
        byte* sectionsJsonPtr,
        int sectionsJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        IReadOnlyList<ComponentEditorGuiLayout> layouts = Array.Empty<ComponentEditorGuiLayout>();
        var code = WithStartupSession(sectionsJsonPtr, sectionsJsonLen, (session, json) =>
            session.Invoke(() =>
                layouts = session.ComponentEditors.Show(
                    JsonSerializer.Deserialize<ComponentEditorSection[]>(json, JsonOptions)
                        ?? throw new ArgumentException("Component editor sections must be an array.")
                )
            )
        );
        if (code == 0)
        {
            PinJson(ref componentEditorSectionsHandle, layouts, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    private static ComponentEditorReply RunComponentEditor(ComponentEditorRequest request)
    {
        lock (StartupGate)
        {
            var session = startupSession
                ?? throw new InvalidOperationException("No managed editor startup session is loaded.");
            ComponentEditorReply? reply = null;
            session.Invoke(() => reply = session.ComponentEditors.Run(request));
            return reply!;
        }
    }
}
