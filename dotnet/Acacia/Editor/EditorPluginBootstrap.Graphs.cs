using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    private static GCHandle _graphExtensionHandle;

    /// <summary>
    /// Run one graph schema, live-adapter, or node-preview operation on the
    /// loaded startup session and write the JSON envelope into a pinned UTF-8
    /// buffer.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupGraph))]
    public static unsafe int RunStartupGraph(
        byte* callJsonPtr,
        int callJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        var replyJson = string.Empty;
        var code = WithStartupSession(callJsonPtr, callJsonLen, (session, callJson) =>
            replyJson = session.CallGraph(callJson)
        );
        if (code == 0)
        {
            PinRawJson(ref _graphExtensionHandle, replyJson, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    private static unsafe void PinRawJson(ref GCHandle handle, string json, byte** resultJsonPtr, int* resultJsonLen)
    {
        if (handle.IsAllocated)
        {
            handle.Free();
        }

        var bytes = Encoding.UTF8.GetBytes(json);
        handle = GCHandle.Alloc(bytes, GCHandleType.Pinned);
        *resultJsonPtr = (byte*)handle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
    }
}
