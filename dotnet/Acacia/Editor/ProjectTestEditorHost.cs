using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Editor;

[EditorBrowsable(EditorBrowsableState.Never)]
public static class ProjectTestEditorHost
{
    // Called by the test bootstrap inside its collectible project assembly
    // context. Each scope shares one entity map and the real authoring session.
    public static Func<IDisposable> CreateScope(nint callback)
    {
        if (callback == 0) throw new ArgumentException("An editor transport callback is required.");
#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
        var host = new NativeEditorHost(new CallbackTransport(callback), presentWindows: false);
        var bridge = new EditorHostBridge(host);
        return () => EditorApi.InstallBridge(bridge);
#else
        throw new EditorBridgeUnavailableException("The selected managed packages do not include the editor authoring transport.");
#endif
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
    private sealed unsafe class CallbackTransport(nint callback) : IEditorHostTransport
    {
        public string Dispatch(string requestJson)
        {
            var dispatch = (delegate* unmanaged[Cdecl]<nint, int, nint, int, int>)callback;
            byte[] request = Encoding.UTF8.GetBytes(requestJson);
            int required;
            fixed (byte* input = request)
                required = dispatch((nint)input, request.Length, 0, 0);
            if (required <= 0 || required > 16 * 1024 * 1024)
                throw new InvalidOperationException($"Editor test transport returned invalid response length {required}.");
            byte[] response = new byte[required];
            fixed (byte* output = response)
            {
                int copied = dispatch(0, 0, (nint)output, response.Length);
                if (copied != required)
                    throw new InvalidOperationException("Editor test transport response changed while being copied.");
            }
            return Encoding.UTF8.GetString(response);
        }
    }
#endif
}
