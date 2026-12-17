using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// Public API consumed by source-generated registration code in user assemblies.
/// Wraps internal P/Invoke calls so user projects never need unsafe blocks or
/// access to internal engine types.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class ScriptRuntime
{
    private static readonly AsyncLocal<bool> EditorPluginContext = new();

    public static bool IsInEditorPluginContext => EditorPluginContext.Value;

    public static IDisposable EnterEditorPluginContext()
    {
        bool previous = EditorPluginContext.Value;
        EditorPluginContext.Value = true;
        return new EditorPluginContextScope(previous);
    }

    private sealed class EditorPluginContextScope(bool previous) : IDisposable
    {
        private bool _disposed;

        public void Dispose()
        {
            if (_disposed)
                return;
            EditorPluginContext.Value = previous;
            _disposed = true;
        }
    }

#if ACACIA_BROWSER
    private const bool BrowserRegistrationBuild = true;
#else
    private const bool BrowserRegistrationBuild = false;
#endif

    public static bool HasNativeRegistrationHost =>
        BrowserRegistrationBuild
        || OperatingSystem.IsBrowser()
        || NativeLibraryResolver.MainProgramHasNativeRegistrationFfi;

    internal static bool HasNativeRegistrationHostForPlatform(
        bool browserBuild,
        bool browserRuntime,
        bool mainProgramHasNativeRegistrationFfi
    ) => browserBuild || browserRuntime || mainProgramHasNativeRegistrationFfi;
}
