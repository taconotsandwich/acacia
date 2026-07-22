using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;
public static partial class PlayModeRuntime
{

    /// <summary>
    /// Exit play mode. Frees all GCHandles still owned by play mode.
    /// Lifecycle teardown (OnDisable, OnDestroy) is handled by Rust through
    /// the ScriptDispatcher before calling this.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_play_exit")]
    public static int Exit()
    {
        return InvokeExit();
    }

    [UnmanagedCallersOnly(EntryPoint = "managed_play_begin_exit")]
    public static int BeginExit()
    {
        return InvokeBeginExit();
    }

    [UnmanagedCallersOnly(EntryPoint = "managed_play_begin_generation")]
    public static int BeginGeneration()
    {
        return InvokeBeginGeneration();
    }

    public static int InvokeBeginGeneration()
    {
        try
        {
            ManagedServiceStartGate.BeginGeneration(
                CanBeginManagedPlayGeneration,
                BeginManagedPlaySubsystems);
            return 0;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine(
                    $"[Acacia] Failed to begin managed play generation: {exception}");
            }
            catch
            {
            }
            return -1;
        }
    }

    private static bool CanBeginManagedPlayGeneration()
    {
        bool canBegin = true;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NET
        canBegin &= SessionManager.CanBeginPlayGeneration;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        canBegin &= HttpServer.CanBeginPlayGeneration;
        canBegin &= AcaciaHttp.CanBeginPlayGeneration;
#endif
        return canBegin;
    }

    private static void BeginManagedPlaySubsystems()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        AcaciaHttp.BeginPlayGeneration();
#endif
    }

    public static int InvokeBeginExit()
    {
        try
        {
            ManagedServiceStartGate.BlockAndWait();
            bool quiesced = true;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NET
            quiesced &= TryQuiesceManagedPlaySubsystem(
                "network sessions",
                SessionManager.QuiesceManagedBackendsForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
            quiesced &= TryQuiesceManagedPlaySubsystem(
                "outbound HTTP",
                AcaciaHttp.QuiesceForPlayExit);
            quiesced &= TryQuiesceManagedPlaySubsystem(
                "HTTP servers",
                HttpServer.QuiesceAllForPlayExit);
#endif
            return quiesced ? 0 : -1;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine(
                    $"[Acacia] Failed to close managed service admission: {exception}");
            }
            catch
            {
            }
            return -1;
        }
    }

    private static bool TryQuiesceManagedPlaySubsystem(
        string subsystem,
        Func<bool> quiesce)
    {
        try
        {
            if (quiesce())
                return true;
            Console.Error.WriteLine(
                $"[Acacia] Failed to quiesce managed {subsystem} for play exit.");
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine(
                    $"[Acacia] Failed to quiesce managed {subsystem} for play exit: {exception}");
            }
            catch
            {
            }
        }
        return false;
    }

    public static int InvokeExit()
    {
        if (InvokeBeginExit() != 0)
            return -1;
        bool succeeded = true;
        succeeded &= RunAdministrativeReset(ContinuationScheduler.Clear);
        succeeded &= RunAdministrativeReset(Events.Clear);
        succeeded &= RunAdministrativeReset(Ecs.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(NativeComponentCache.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(EntityFrameCache.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(TransformFrameCache.ResetForPlayExit);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        succeeded &= RunAdministrativeReset(Input.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(InputCallbackDispatcher.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(SchemeChangedDispatcher.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NET
        succeeded &= RunAdministrativeReset(SessionManager.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        succeeded &= RunAdministrativeReset(AcaciaHttp.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(ServerHttp.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_STORAGE
        succeeded &= RunAdministrativeReset(Persistence.SaveSystem.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Persistence.PersistenceRegistry.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERA
        succeeded &= RunAdministrativeReset(Tweening.TweenSequenceRunner.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Tweening.TweenCallbackRegistry.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Tweening.TweenBindingCache.ResetForPlayExit);
#endif
#if (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERA) && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D)
        succeeded &= RunAdministrativeReset(Cinemachine.VirtualCamera2D.ResetForPlayExit);
#endif
#if (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERA) && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER3D)
        succeeded &= RunAdministrativeReset(Cinemachine.VirtualCamera3D.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
        succeeded &= RunAdministrativeReset(Timeline.TimelineBlendCoordinator.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Timeline.TimelineRegistry.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Timeline.MethodCallBinder.ResetForPlayExit);
#endif
        succeeded &= RunAdministrativeReset(ScriptRuntime.ClearManagedScriptFactories);
        succeeded &= RunAdministrativeReset(ScriptReferenceRuntime.ResetForReload);
        succeeded &= RunAdministrativeReset(ScriptRuntime.ResetFieldMapLoadState);
        succeeded &= RunAdministrativeReset(ScriptSerializer.ClearGeneratedBindings);
        ulong[] handles;
        lock (ActiveGCHandlesGate)
        {
            handles = ActiveGCHandles.ToArray();
        }
        foreach (ulong handle in handles)
        {
            succeeded &= RunAdministrativeReset(() => ReleaseOwnedGCHandle(handle));
        }
        succeeded &= RunAdministrativeReset(MarshalHelper.FreeAllForAdministrativeExit);
        succeeded &= ActiveGCHandleCount == 0 && MarshalHelper.AllocatedCount == 0;
        succeeded &= RunAdministrativeReset(
            ScriptReferenceHandleRegistry.ReleaseAllForAdministrativeExit);
        return succeeded ? 0 : -1;
    }

    internal static void ResetManagedPlayForTests()
    {
        if (InvokeBeginExit() != 0)
            throw new InvalidOperationException("Managed play test cleanup failed.");
        bool succeeded = true;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NET
        succeeded &= RunAdministrativeReset(SessionManager.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        succeeded &= RunAdministrativeReset(AcaciaHttp.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(ServerHttp.ResetForPlayExit);
#endif
        if (!succeeded)
            throw new InvalidOperationException("Managed service test cleanup failed.");
        ManagedServiceStartGate.ResetForTests();
    }

    private static bool RunAdministrativeReset(Action reset)
    {
        try
        {
            reset();
            return true;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Administrative play exit failed: {exception}");
            }
            catch
            {
            }
            return false;
        }
    }

    private static bool RunAdministrativeReset(Func<bool> reset)
    {
        try
        {
            return reset();
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Administrative play exit failed: {exception}");
            }
            catch
            {
            }
            return false;
        }
    }

    /// <summary>
    /// Free a response buffer allocated by Enter.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_play_free")]
    public static void Free(nint ptr)
    {
        InvokeFree(ptr);
    }

    public static void InvokeFree(nint ptr)
    {
        if (ptr == 0)
            return;

        var handlesToRelease = new List<ulong>();
        try
        {
            lock (ActiveGCHandlesGate)
            {
                if (EnterResponses.Remove(ptr, out EnterResponseOwnership? ownership))
                {
                    for (int index = 0; index < ownership.Handles.Length; index++)
                    {
                        ulong expectedHandle = ownership.Handles[index];
                        if (EnterResponseRecords.TryGetValue(
                                expectedHandle,
                                out EnterResponseRecordOwner owner) &&
                            ReferenceEquals(owner.Response, ownership) &&
                            owner.Index == index)
                        {
                            EnterResponseRecords.Remove(expectedHandle);
                        }

                        ulong recordHandle = unchecked((ulong)Marshal.ReadInt64(
                            ptr,
                            checked(index * 32 + 16)));
                        if (ownership.Pending[index] &&
                            recordHandle == expectedHandle &&
                            ActiveGCHandles.Remove(expectedHandle))
                        {
                            ownership.Pending[index] = false;
                            handlesToRelease.Add(expectedHandle);
                        }
                    }
                }
            }

            foreach (ulong handle in handlesToRelease)
                ReleaseTakenGCHandle(handle, null);
        }
        finally
        {
            Marshal.FreeHGlobal(ptr);
        }
    }

    /// <summary>
    /// Merge the project's authored renderer asset additively onto the
    /// plugin-assembled runtime pipeline. Invoked once at startup by the Rust
    /// runtime, after the plugin pipeline is built and after the asset cache is
    /// populated, before the first rendered frame.
    ///
    /// Returns 0 on success (including the clean no-op when no renderer asset is
    /// configured) and -1 on failure (unloadable renderer, unknown feature id,
    /// rendering-path mismatch, ...). On failure the error is written to stderr
    /// so the native caller can surface it as a hard, visible startup failure.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_apply_project_renderer")]
    public static int ApplyProjectRenderer(int sourceKind)
    {
        return InvokeApplyProjectRenderer(sourceKind);
    }

    public static int InvokeApplyProjectRenderer(int sourceKind)
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER3D
        try
        {
            AcaciaRenderPipeline.ApplyProjectSettings((AcaciaRenderSourceKind)sourceKind);
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[Acacia] PlayModeRuntime.ApplyProjectRenderer failed: {ex}");
            return -1;
        }
#else
        return 0;
#endif
    }

}
