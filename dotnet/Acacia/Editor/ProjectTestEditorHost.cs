using System.ComponentModel;

namespace Acacia.Editor;

[EditorBrowsable(EditorBrowsableState.Never)]
public static class ProjectTestEditorHost
{
    // Called by the test bootstrap inside its collectible project assembly
    // context. Each scope shares one entity map and the real authoring session.
    public static unsafe Func<IDisposable> CreateScope(nint callback)
    {
        if (callback == 0)
            throw new ArgumentException("An editor transport callback is required.");
#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
        var host = new NativeEditorHost(
            new CallbackEditorHostTransport(() => (delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>)callback),
            presentWindows: false
        );
        var bridge = new EditorHostBridge(host);
        return () => EditorApi.InstallBridge(bridge);
#else
        throw new EditorBridgeUnavailableException(
            "The selected managed packages do not include the editor authoring transport."
        );
#endif
    }
}
