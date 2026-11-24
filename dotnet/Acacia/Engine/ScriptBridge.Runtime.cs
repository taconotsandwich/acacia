using System.Runtime.InteropServices;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Networking;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
using Acacia.Engine.Particles;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
using Acacia.Engine.Video;
#endif

namespace Acacia.Engine;

public static partial class ScriptBridge
{
    public static void InvokeSwapEvents()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputDeviceEventDispatcher.DrainAndDispatch();
        // Capture the prior frame before callbacks can enqueue new changes.
        SchemeChangedDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        InputProviderRuntime.DispatchMaps();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        AudioEventDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
        ParticleEventDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
        VideoEvents.DrainAndDispatch();
#endif
        Events.Swap();
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputCallbackDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        NetPump.Tick();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PERSISTENCE
        Persistence.SaveSystem.TickAsyncOperations();
        Persistence.SaveSystem.TickAutoSave(Time.DeltaTime);
#endif
        ContinuationScheduler.Tick();
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING
        if (Tweening.TweenCallbackRegistry.LiveCount != 0)
            Tweening.TweenPlugin.DrainQueuedCompletions();
#endif
    }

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
