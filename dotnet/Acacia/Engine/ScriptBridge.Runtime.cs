using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Networking;
#endif

namespace Acacia.Engine;

public static partial class ScriptBridge
{
    public static void InvokeSwapEvents()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputProviderRuntime.DispatchMaps();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        AudioEventDispatcher.ReleaseAbandonedInstances();
#endif
        EngineEventDispatcher.DrainAndDispatchAll();
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputRebindDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        NetPump.Tick();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PERSISTENCE
        Persistence.NativeSaveOperation.Tick();
        Persistence.SaveSystem.TickAutoSave(Time.DeltaTime);
        Persistence.Options.DispatchChanges();
#endif
        ContinuationScheduler.Tick();
    }

    /// <summary>Resumes the scripts that wait for the fixed step, before its <c>IFixedUpdate</c>.</summary>
    internal static void InvokeFixedUpdateWaits() => ContinuationScheduler.Tick(Phase.FixedUpdate);

    /// <summary>Resumes the scripts that wait for the end of the frame.</summary>
    internal static void InvokeEndOfFrameWaits() => ContinuationScheduler.Tick(Phase.EndOfFrame);

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    /// <summary>Runs the input <c>FixedStep</c> handlers for one fixed step, before its <c>IFixedUpdate</c>.</summary>
    public static void InvokeInputFixedStep() => InputFixedStep.Dispatch();

    public static void InvokeInputProviders() => InputProviderRuntime.Poll();
#endif

    /// <summary>
    /// Register a native plugin library path so native imports can resolve it.
    /// Called from Rust after a plugin dylib is loaded.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_register_plugin_library")]
    public static void RegisterPluginLibrary(nint namePtr, int nameLen, nint pathPtr, int pathLen)
    {
        InvokeRegisterPluginLibrary(namePtr, nameLen, pathPtr, pathLen);
    }

    public static void InvokeRegisterPluginLibrary(nint namePtr, int nameLen, nint pathPtr, int pathLen)
    {
        try
        {
            var name = Marshal.PtrToStringUTF8(namePtr, nameLen)!;
            var path = Marshal.PtrToStringUTF8(pathPtr, pathLen)!;
            NativeLibraryResolver.RegisterPluginLibrary(name, path);
        }
        catch
        {
            // Best-effort -- don't crash the engine
        }
    }

    /// <summary>
    /// Unregister a native plugin library so native imports no longer resolve it.
    /// Called from Rust when a plugin is unloaded.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_unregister_plugin_library")]
    public static void UnregisterPluginLibrary(nint namePtr, int nameLen)
    {
        InvokeUnregisterPluginLibrary(namePtr, nameLen);
    }

    public static void InvokeUnregisterPluginLibrary(nint namePtr, int nameLen)
    {
        try
        {
            var name = Marshal.PtrToStringUTF8(namePtr, nameLen)!;
            NativeLibraryResolver.UnregisterPluginLibrary(name);
        }
        catch
        {
            // Best-effort
        }
    }

    /// <summary>
    /// Install the native-plugin import resolver on <paramref name="assembly"/>.
    /// Required because NativeLibrary.SetDllImportResolver is per-assembly, so each
    /// assembly that declares native imports against a native plugin must opt in. The
    /// generated GeneratedRuntimeBootstrap module initializer calls this for the
    /// user game assembly.
    /// </summary>
    public static void InstallPluginResolver(System.Reflection.Assembly assembly)
    {
        NativeLibraryResolver.EnsureInstalledFor(assembly);
    }
}
