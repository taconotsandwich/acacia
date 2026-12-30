using System.Runtime.InteropServices;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using Acacia.Engine.Http;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Networking;
#endif

namespace Acacia.Engine.CompilerServices;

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
            ManagedServiceStartGate.BeginGeneration(CanBeginManagedPlayGeneration, BeginManagedPlaySubsystems);
            return 0;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Failed to begin managed play generation: {exception}");
            }
            catch { }
            return -1;
        }
    }

    private static bool CanBeginManagedPlayGeneration()
    {
        bool canBegin = true;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        canBegin &= SessionManager.CanBeginPlayGeneration;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        canBegin &= HttpServer.CanBeginPlayGeneration;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        canBegin &= AcaciaHttp.CanBeginPlayGeneration;
#endif
        return canBegin;
    }

    private static void BeginManagedPlaySubsystems()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputProviderRuntime.BeginGeneration();
#endif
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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
            quiesced &= TryQuiesceManagedPlaySubsystem(
                "network sessions",
                SessionManager.QuiesceManagedBackendsForPlayExit
            );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
            quiesced &= TryQuiesceManagedPlaySubsystem("outbound HTTP", AcaciaHttp.QuiesceForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
            quiesced &= TryQuiesceManagedPlaySubsystem("HTTP servers", HttpServer.QuiesceAllForPlayExit);
#endif
            return quiesced ? 0 : -1;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Failed to close managed service admission: {exception}");
            }
            catch { }
            return -1;
        }
    }

    internal static int InvokeResumeGeneration()
    {
        try
        {
            ManagedServiceStartGate.ResumeGeneration(ResumeManagedPlaySubsystems);
            return 0;
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Failed to reopen managed play generation: {exception}");
            }
            catch { }
            return -1;
        }
    }

    private static void ResumeManagedPlaySubsystems()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        SessionManager.ResumeManagedPlayGeneration();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        AcaciaHttp.ResumePlayGeneration();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        HttpServer.ResumeAllForPlayGeneration();
#endif
    }

    private static bool TryQuiesceManagedPlaySubsystem(string subsystem, Func<bool> quiesce)
    {
        try
        {
            if (quiesce())
                return true;
            Console.Error.WriteLine($"[Acacia] Failed to quiesce managed {subsystem} for play exit.");
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia] Failed to quiesce managed {subsystem} for play exit: {exception}");
            }
            catch { }
        }
        return false;
    }

    public static int InvokeExit()
    {
        if (InvokeBeginExit() != 0)
            return -1;
        bool succeeded = true;
        succeeded &= RunAdministrativeReset(ContinuationScheduler.Clear);
        succeeded &= RunAdministrativeReset(Application.ResetPlayStateForExit);
        succeeded &= RunAdministrativeReset(Events.Clear);
        succeeded &= RunAdministrativeReset(Ecs.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(NativeComponentCache.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(EntityFrameCache.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(TransformFrameCache.ResetForPlayExit);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        succeeded &= RunAdministrativeReset(AudioEventDispatcher.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        succeeded &= RunAdministrativeReset(InputSession.End);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        succeeded &= RunAdministrativeReset(SessionManager.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Application.ResetPlayStateForExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        succeeded &= RunAdministrativeReset(AcaciaHttp.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        succeeded &= RunAdministrativeReset(ServerHttp.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PERSISTENCE
        succeeded &= RunAdministrativeReset(Persistence.SaveSystem.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(PersistenceRegistry.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING
        succeeded &= RunAdministrativeReset(Tweening.TweenCallbackRegistry.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Tweening.TweenBindingCache.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERAS
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
        succeeded &= RunAdministrativeReset(Cameras2D.VirtualCamera2D.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
        succeeded &= RunAdministrativeReset(Cameras3D.VirtualCamera3D.ResetForPlayExit);
#endif
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
        succeeded &= RunAdministrativeReset(Timeline.TimelineBlendCoordinator.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Timeline.TimelineRegistry.ResetForPlayExit);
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
        succeeded &= RunAdministrativeReset(ScriptReferenceHandleRegistry.ReleaseAllForAdministrativeExit);
        return succeeded ? 0 : -1;
    }

    internal static void ResetManagedPlayForTests()
    {
        if (InvokeBeginExit() != 0)
            throw new InvalidOperationException("Managed play test cleanup failed.");
        bool succeeded = true;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        succeeded &= RunAdministrativeReset(SessionManager.ResetForPlayExit);
        succeeded &= RunAdministrativeReset(Application.ResetPlayStateForExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
        succeeded &= RunAdministrativeReset(AcaciaHttp.ResetForPlayExit);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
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
            catch { }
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
            catch { }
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
                        if (
                            EnterResponseRecords.TryGetValue(expectedHandle, out EnterResponseRecordOwner owner)
                            && ReferenceEquals(owner.Response, ownership)
                            && owner.Index == index
                        )
                        {
                            EnterResponseRecords.Remove(expectedHandle);
                        }

                        ulong recordHandle = unchecked((ulong)Marshal.ReadInt64(ptr, checked(index * 32 + 16)));
                        if (
                            ownership.Pending[index]
                            && recordHandle == expectedHandle
                            && ActiveGCHandles.Remove(expectedHandle)
                        )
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
}
