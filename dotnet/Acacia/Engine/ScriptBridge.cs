using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Bridge between the Rust dispatcher and managed script instances.
/// These methods are called from Rust via function pointers.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class ScriptBridge
{
    [UnmanagedCallersOnly(EntryPoint = "managed_script_dispatch_packet")]
    public static uint DispatchPacket(nint packetPtr, uint packetLen) =>
        InvokeDispatchPacket(packetPtr, packetLen);

    public static uint InvokeDispatchPacket(nint packetPtr, uint packetLen) =>
        ScriptDispatchPacket.Invoke(packetPtr, packetLen);

    public static void InvokeBeginScriptFrame()
    {
        EntityFrameCache.Begin();
    }

    public static void InvokeEndScriptFrame()
    {
        EntityFrameCache.End();
    }

    /// <summary>
    /// Runs a callback dispatch with exception containment.
    ///
    /// Every method below is reached from an <c>[UnmanagedCallersOnly]</c>
    /// entry point. User code and <see cref="AcaciaScript.BindDimensionalTransform"/>
    /// (a dimensional script on a mismatched node) can throw, and a managed
    /// exception crossing the unmanaged boundary is undefined behaviour under
    /// NativeAOT. Each entry point routes through here so a throw is logged on
    /// the managed-error channel and swallowed rather than tearing down the
    /// native caller.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void Guard(string operation, ulong gcHandle, Action body)
    {
        GuardWithFatalSignal(operation, gcHandle, body);
    }

    /// <summary>
    /// The guard body shared by <see cref="Guard"/> and the batched dispatch
    /// loop. Returns <c>true</c> when the callback threw
    /// <see cref="EngineAccessException"/> and a fatal was reported to the
    /// native channel, so the batch loop can stop dispatching the remaining
    /// scripts of the phase (the native caller panics on the pending fatal
    /// right after the crossing returns).
    /// </summary>
    internal static bool GuardWithFatalSignal(string operation, ulong gcHandle, Action body)
    {
        // Mark this as the engine's script-dispatch thread before any user code
        // runs, so the woven field accessors' thread check (ScriptThread) sees a
        // marked thread here and an unmarked one on any user-spawned thread.
        ScriptThread.MarkCurrent();
        var fatal = false;
        var callbackSucceeded = false;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        try
        {
            EntityFrameCache.Begin();
            TransformFrameCache.Begin();
            body();
            callbackSucceeded = true;
        }
        catch (EngineAccessException ex)
        {
            // Engine-state misuse is not a recoverable gameplay error: route it to
            // the native fatal channel (which halts the world) instead of
            // swallowing it. Must not rethrow -- a managed exception unwinding
            // across the managed->native boundary is undefined behaviour under
            // NativeAOT, so the guard contains it and reports it here.
            EngineAccessFatal.Report(ex);
            fatal = true;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(
                $"[Acacia] Script callback '{operation}' (gcHandle {gcHandle:X}) threw and was contained: {ex}");
        }
        finally
        {
            try
            {
                if (callbackSucceeded)
                    ScriptOwnerCache.EndImplicitWriteBatch();
                else
                    ScriptOwnerCache.DiscardImplicitWriteBatch();
            }
            catch (EngineAccessException ex)
            {
                callbackSucceeded = false;
                EngineAccessFatal.Report(ex);
                fatal = true;
            }
            catch (Exception ex)
            {
                callbackSucceeded = false;
                Console.Error.WriteLine(
                    $"[Acacia] Script callback '{operation}' field flush threw and was contained: {ex}");
            }
            try
            {
                if (callbackSucceeded)
                    TransformFrameCache.End();
                else
                    TransformFrameCache.DiscardCallback();
                EntityFrameCache.End();
            }
            catch (Exception ex)
            {
                EntityFrameCache.Discard();
                TransformFrameCache.Discard();
                Console.Error.WriteLine(
                    $"[Acacia] Script callback '{operation}' transform flush threw and was contained: {ex}");
            }
        }
        return fatal;
    }

    internal static Exception? GuardForDispatchPacket(
        string operation,
        ulong gcHandle,
        Action body)
    {
        ScriptThread.MarkCurrent();
        Exception? fatal = null;
        var callbackSucceeded = false;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        try
        {
            EntityFrameCache.Begin();
            TransformFrameCache.Begin();
            body();
            callbackSucceeded = true;
        }
        catch (Exception error) when (IsDispatchFatal(error))
        {
            fatal = error;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(
                $"[Acacia] Script callback '{operation}' (gcHandle {gcHandle:X}) threw and was contained: {error}");
        }
        finally
        {
            try
            {
                if (callbackSucceeded)
                    ScriptOwnerCache.EndImplicitWriteBatch();
                else
                    ScriptOwnerCache.DiscardImplicitWriteBatch();
            }
            catch (Exception error)
            {
                callbackSucceeded = false;
                if (IsDispatchFatal(error))
                {
                    fatal ??= error;
                }
                else
                {
                    Console.Error.WriteLine(
                        $"[Acacia] Script callback '{operation}' field flush threw and was contained: {error}");
                }
            }
            try
            {
                if (callbackSucceeded)
                    TransformFrameCache.End();
                else
                    TransformFrameCache.DiscardCallback();
                EntityFrameCache.End();
            }
            catch (Exception error)
            {
                EntityFrameCache.Discard();
                TransformFrameCache.Discard();
                if (IsDispatchFatal(error))
                {
                    fatal ??= error;
                }
                else
                {
                    Console.Error.WriteLine(
                        $"[Acacia] Script callback '{operation}' transform flush threw and was contained: {error}");
                }
            }
        }
        return fatal;
    }

    internal static Exception? CompleteTransformPhase(Exception? fatal)
    {
        try
        {
            TransformFrameCache.EndPhase();
        }
        catch (Exception error)
        {
            TransformFrameCache.Discard();
            if (fatal is not null)
            {
                Console.Error.WriteLine(
                    $"[Acacia] Managed phase transform flush failed after a fatal callback: {error}");
                return fatal;
            }
            if (IsDispatchFatal(error))
                return error;
            Console.Error.WriteLine(
                $"[Acacia] Managed phase transform flush threw and was contained: {error}");
        }
        return fatal;
    }

    private static bool IsDispatchFatal(Exception error) =>
        error is EngineAccessException or IScriptDispatchFatal ||
        error is ScriptPacketException { Fatal: true };

    private static AcaciaScript RequireBehaviour(ulong gcHandle, string operation)
    {
        try
        {
            return MarshalHelper.GetBehaviour(gcHandle) ??
                throw new ScriptDispatchFatalException(
                    $"Script callback '{operation}' could not resolve exact GCHandle 0x{gcHandle:X}.");
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                $"Script callback '{operation}' could not validate exact GCHandle 0x{gcHandle:X}.",
                error);
        }
    }

    public static void InvokeBindAttachment(
        ulong gcHandle,
        ulong entityBits,
        ulong scriptTypeId,
        ulong attachmentIdentity,
        byte enabled)
    {
        if (gcHandle == 0 || entityBits == 0 || scriptTypeId == 0 || attachmentIdentity == 0)
        {
            throw new ScriptDispatchFatalException(
                "Script attachment binding contains a reserved zero identity.");
        }
        if (enabled > 1)
            throw new ScriptDispatchFatalException("Script attachment enabled state is not canonical.");

        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeBindAttachment));
        PlayModeRuntime.TrackGCHandle(gcHandle);
        ulong actualTypeId = behaviour.ScriptTypeId;
        if (actualTypeId != scriptTypeId)
        {
            throw new ScriptDispatchFatalException(
                $"Script attachment type mismatch: dispatch type 0x{scriptTypeId:X}, managed type 0x{actualTypeId:X}.");
        }

        try
        {
            behaviour.BindAttachment(
                new Entity { Bits = entityBits },
                attachmentIdentity,
                enabled != 0);
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                "Script attachment binding failed before lifecycle dispatch.",
                error);
        }
    }

    public static void InvokeAwake(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeAwake));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () => ((IAwake)behaviour).Awake());
    }

    public static void InvokeEnable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeEnable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryActivateLifecycle() && behaviour is IOnEnable enable)
            InvokeAsCurrent(behaviour, enable.OnEnable);
    }

    public static void InvokeDisable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeDisable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryDeactivateLifecycle() && behaviour is IOnDisable disable)
            InvokeAsCurrent(behaviour, disable.OnDisable);
    }

    public static void InvokeStart(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeStart));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () => ((IStart)behaviour).Start());
    }

    public static void InvokeUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeUpdate));

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.Update;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, () => ((IUpdate)behaviour).Update());
    }

    public static void InvokeFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeFixedUpdate));

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.FixedUpdate;
        Time.FixedDeltaTime = fixedDeltaTime;
        InvokeAsCurrent(behaviour, () => ((IFixedUpdate)behaviour).FixedUpdate());
    }

    public static void InvokeLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeLateUpdate));

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.LateUpdate;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, () => ((ILateUpdate)behaviour).LateUpdate());
    }

    public static void InvokeDestroy(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript? behaviour = null;
        try
        {
            behaviour = RequireBehaviour(gcHandle, nameof(InvokeDestroy));
            try
            {
                BindScript(behaviour, entityBits);
            }
            finally
            {
                behaviour.DeactivateLifecycleForRelease();
            }
            if (behaviour is IOnDestroy destroy)
            {
                InvokeAsCurrent(behaviour, destroy.OnDestroy);
            }
        }
        finally
        {
            PlayModeRuntime.ReleaseDispatchedGCHandle(gcHandle, behaviour);
        }
    }

    internal static void InvokeEntityDestroyed(ulong entityBits)
    {
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits));

        try
        {
            ContinuationScheduler.PurgeEntity(entityBits);
        }
        finally
        {
            try
            {
                ScriptOwnerCache.EvictEntity(entityBits);
            }
            finally
            {
                NativeComponentCache.RemoveEntity(new Entity { Bits = entityBits });
            }
        }
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    public static void InvokeCollision3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        ContactPoint3D[] contacts,
        float totalImpulse)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeCollision3D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new CollisionEvent3D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                contacts,
                totalImpulse,
                (PhysicsEventPhase3D)kind);
            Events.SendTo(behaviour, evt);
        });
    }

    public static void InvokeTrigger3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeTrigger3D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new TriggerEvent3D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                (PhysicsEventPhase3D)kind);
            Events.SendTo(behaviour, evt);
        });
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    public static void InvokeCollision2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        ContactPoint2D[] contacts,
        float totalNormalImpulse,
        float totalTangentImpulse)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeCollision2D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new CollisionEvent2D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                contacts,
                totalNormalImpulse,
                totalTangentImpulse,
                (PhysicsEventPhase2D)kind);
            Events.SendTo(behaviour, evt);
        });
    }

    public static void InvokeTrigger2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeTrigger2D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new TriggerEvent2D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                (PhysicsEventPhase2D)kind);
            Events.SendTo(behaviour, evt);
        });
    }
#endif

    private static void InvokeAsCurrent(AcaciaScript behaviour, Action callback)
    {
        AcaciaScript? previous = AcaciaScript.Current;
        AcaciaScript.Current = behaviour;
        try
        {
            callback();
        }
        finally
        {
            AcaciaScript.Current = previous;
        }
    }

    private static void BindScript(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Entity { Bits = entityBits };
        behaviour.Entity = new EntityRef(entity);
        behaviour.BindDimensionalTransform(entity);
    }

    public static void InvokeSwapEvents()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
        ParticleEventDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
        VideoEvents.DrainAndDispatch();
#endif
        Events.Swap();
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputCallbackDispatcher.DrainAndDispatch();
        SchemeChangedDispatcher.DrainAndDispatch();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NET
        NetPump.Tick();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_STORAGE
        Persistence.SaveSystem.TickAsyncOperations();
        Persistence.SaveSystem.TickAutoSave(Time.DeltaTime);
#endif
        ContinuationScheduler.Tick();
    }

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

    // -----------------------------------------------------------------------
    // Play mode lifecycle is handled by PlayModeRuntime.cs (unified dispatch)
    // -----------------------------------------------------------------------
}
