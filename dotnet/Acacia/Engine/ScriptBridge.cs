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
    [UnmanagedCallersOnly(EntryPoint = "managed_begin_script_frame")]
    public static void BeginScriptFrame()
    {
        InvokeBeginScriptFrame();
    }

    public static void InvokeBeginScriptFrame()
    {
        EntityFrameCache.Begin();
    }

    [UnmanagedCallersOnly(EntryPoint = "managed_end_script_frame")]
    public static void EndScriptFrame()
    {
        InvokeEndScriptFrame();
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
        // Mark this as the engine's script-dispatch thread before any user code
        // runs, so the woven field accessors' thread check (ScriptThread) sees a
        // marked thread here and an unmarked one on any user-spawned thread.
        ScriptThread.MarkCurrent();
        try
        {
            EntityFrameCache.Begin();
            TransformFrameCache.Begin();
            body();
        }
        catch (EngineAccessException ex)
        {
            // Engine-state misuse is not a recoverable gameplay error: route it to
            // the native fatal channel (which halts the world) instead of
            // swallowing it. Must not rethrow -- a managed exception unwinding
            // across the managed->native boundary is undefined behaviour under
            // NativeAOT, so the guard contains it and reports it here.
            EngineAccessFatal.Report(ex);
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
                TransformFrameCache.End();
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
    }

    /// <summary>Invokes Awake on a managed behaviour and binds its entity handles.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_awake")]
    public static void OnAwake(ulong gcHandle, ulong entityBits)
    {
        Guard(nameof(OnAwake), gcHandle, () => InvokeAwake(gcHandle, entityBits));
    }

    public static void InvokeAwake(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        AcaciaScript.Current = behaviour;
        ((IAwake)behaviour).Awake();
        AcaciaScript.Current = null;
    }

    /// <summary>Invokes OnEnable on a managed behaviour.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_enable")]
    public static void OnEnable(ulong gcHandle, ulong entityBits)
    {
        Guard(nameof(OnEnable), gcHandle, () => InvokeEnable(gcHandle, entityBits));
    }

    public static void InvokeEnable(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        behaviour.ResetDisableToken();
        behaviour.SetManagedEnabled(true);
        ((IOnEnable)behaviour).OnEnable();
    }

    /// <summary>Invokes OnDisable on a managed behaviour.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_disable")]
    public static void OnDisable(ulong gcHandle, ulong entityBits)
    {
        Guard(nameof(OnDisable), gcHandle, () => InvokeDisable(gcHandle, entityBits));
    }

    public static void InvokeDisable(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        behaviour.CancelDisable();
        behaviour.SetManagedEnabled(false);
        ((IOnDisable)behaviour).OnDisable();
    }

    /// <summary>Invokes Start on a managed behaviour and binds its entity handles.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_start")]
    public static void OnStart(ulong gcHandle, ulong entityBits)
    {
        Guard(nameof(OnStart), gcHandle, () => InvokeStart(gcHandle, entityBits));
    }

    public static void InvokeStart(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        AcaciaScript.Current = behaviour;
        ((IStart)behaviour).Start();
        AcaciaScript.Current = null;
    }

    /// <summary>Invokes Update on a managed behaviour with the current delta time.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_update")]
    public static void OnUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        Guard(nameof(OnUpdate), gcHandle, () => InvokeUpdate(gcHandle, entityBits, deltaTime));
    }

    public static void InvokeUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.Update;
        Time.DeltaTime = deltaTime;
        AcaciaScript.Current = behaviour;
        ((IUpdate)behaviour).Update();
        AcaciaScript.Current = null;
    }

    /// <summary>Invokes FixedUpdate on a managed behaviour with the fixed delta time.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_fixed_update")]
    public static void OnFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime)
    {
        Guard(nameof(OnFixedUpdate), gcHandle, () => InvokeFixedUpdate(gcHandle, entityBits, fixedDeltaTime));
    }

    public static void InvokeFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.FixedUpdate;
        Time.FixedDeltaTime = fixedDeltaTime;
        AcaciaScript.Current = behaviour;
        ((IFixedUpdate)behaviour).FixedUpdate();
        AcaciaScript.Current = null;
    }

    /// <summary>Invokes LateUpdate on a managed behaviour.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_late_update")]
    public static void OnLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        Guard(nameof(OnLateUpdate), gcHandle, () => InvokeLateUpdate(gcHandle, entityBits, deltaTime));
    }

    public static void InvokeLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        Acacia.CurrentPhase = Phase.LateUpdate;
        Time.DeltaTime = deltaTime;
        AcaciaScript.Current = behaviour;
        ((ILateUpdate)behaviour).LateUpdate();
        AcaciaScript.Current = null;
    }

    /// <summary>Invokes OnDestroy on a managed behaviour and frees its GCHandle.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_destroy")]
    public static void OnDestroy(ulong gcHandle, ulong entityBits)
    {
        Guard(nameof(OnDestroy), gcHandle, () => InvokeDestroy(gcHandle, entityBits));
    }

    public static void InvokeDestroy(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        // Cancel async tokens and purge orphaned continuations before OnDestroy.
        behaviour.CancelDestroy();
        behaviour.SetManagedEnabled(false);
        ContinuationScheduler.PurgeEntity(entityBits);
        ((IOnDestroy)behaviour).OnDestroy();
        ManagedComponentStore.Untrack(behaviour);
        NativeComponentCache.RemoveEntity(new Entity { Bits = entityBits });
        MarshalHelper.Free(gcHandle);
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    /// <summary>Dispatches a 3D collision event to the managed event bus.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_collision_3d")]
    public static void OnCollision3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        IntPtr contactsPtr,
        int contactsLen,
        float totalImpulse)
    {
        Guard(nameof(OnCollision3D), gcHandle, () =>
            InvokeCollision3D(gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalImpulse));
    }

    public static void InvokeCollision3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        IntPtr contactsPtr,
        int contactsLen,
        float totalImpulse)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        var contacts = new ContactPoint3D[contactsLen];
        unsafe
        {
            var ptr = (FfiContactPoint3D*)contactsPtr;
            for (int i = 0; i < contactsLen; i++)
            {
                var c = ptr[i];
                contacts[i] = new ContactPoint3D(
                    new System.Numerics.Vector3(c.PositionX, c.PositionY, c.PositionZ),
                    new System.Numerics.Vector3(c.NormalX, c.NormalY, c.NormalZ),
                    c.Penetration,
                    c.Impulse);
            }
        }

        var selfEntity = new Entity { Bits = entityBits };
        var otherEntity = new Entity { Bits = otherEntityBits };
        var evt = new CollisionEvent3D(
            Node.TryFromEntity(selfEntity) ?? behaviour.Node,
            Node.TryFromEntity(otherEntity),
            contacts,
            totalImpulse,
            (PhysicsEventPhase3D)kind);

        Events.SendTo(behaviour, evt);
    }

    /// <summary>Dispatches a 3D trigger event to the managed event bus.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_trigger_3d")]
    public static void OnTrigger3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        Guard(nameof(OnTrigger3D), gcHandle, () =>
            InvokeTrigger3D(gcHandle, entityBits, otherEntityBits, kind));
    }

    public static void InvokeTrigger3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        var selfEntity = new Entity { Bits = entityBits };
        var otherEntity = new Entity { Bits = otherEntityBits };
        var evt = new TriggerEvent3D(
            Node.TryFromEntity(selfEntity) ?? behaviour.Node,
            Node.TryFromEntity(otherEntity),
            (PhysicsEventPhase3D)kind);

        Events.SendTo(behaviour, evt);
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    /// <summary>Dispatches a 2D collision event to the managed event bus.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_collision_2d")]
    public static void OnCollision2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        IntPtr contactsPtr,
        int contactsLen,
        float totalNormalImpulse,
        float totalTangentImpulse)
    {
        Guard(nameof(OnCollision2D), gcHandle, () =>
            InvokeCollision2D(gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalNormalImpulse, totalTangentImpulse));
    }

    public static void InvokeCollision2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        IntPtr contactsPtr,
        int contactsLen,
        float totalNormalImpulse,
        float totalTangentImpulse)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        var contacts = new ContactPoint2D[contactsLen];
        unsafe
        {
            var ptr = (FfiContactPoint2D*)contactsPtr;
            for (int i = 0; i < contactsLen; i++)
            {
                var c = ptr[i];
                contacts[i] = new ContactPoint2D(
                    new System.Numerics.Vector2(c.PositionX, c.PositionY),
                    new System.Numerics.Vector2(c.NormalX, c.NormalY),
                    c.Penetration,
                    c.Impulse);
            }
        }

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
    }

    /// <summary>Dispatches a 2D trigger event to the managed event bus.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_on_trigger_2d")]
    public static void OnTrigger2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        Guard(nameof(OnTrigger2D), gcHandle, () =>
            InvokeTrigger2D(gcHandle, entityBits, otherEntityBits, kind));
    }

    public static void InvokeTrigger2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        BindScript(behaviour, entityBits);
        var selfEntity = new Entity { Bits = entityBits };
        var otherEntity = new Entity { Bits = otherEntityBits };
        var evt = new TriggerEvent2D(
            Node.TryFromEntity(selfEntity) ?? behaviour.Node,
            Node.TryFromEntity(otherEntity),
            (PhysicsEventPhase2D)kind);

        Events.SendTo(behaviour, evt);
    }
#endif

    /// <summary>Copies managed serialized fields into the ECS blob (managed -> ECS).</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_sync_to_ecs")]
    public static void SyncToEcs(ulong gcHandle, nint blobPtr, uint blobSize)
    {
        Guard(nameof(SyncToEcs), gcHandle, () => InvokeSyncToEcs(gcHandle, blobPtr, blobSize));
    }

    public static void InvokeSyncToEcs(ulong gcHandle, nint blobPtr, uint blobSize)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        if (SyncRegistry.TryGet(behaviour.ScriptTypeId, out var entry))
            entry.ToEcs(behaviour, blobPtr);
    }

    /// <summary>Copies ECS blob into managed serialized fields (ECS -> managed).</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_sync_from_ecs")]
    public static void SyncFromEcs(ulong gcHandle, nint blobPtr, uint blobSize)
    {
        Guard(nameof(SyncFromEcs), gcHandle, () => InvokeSyncFromEcs(gcHandle, blobPtr, blobSize));
    }

    public static void InvokeSyncFromEcs(ulong gcHandle, nint blobPtr, uint blobSize)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;

        if (SyncRegistry.TryGet(behaviour.ScriptTypeId, out var entry))
            entry.FromEcs(blobPtr, behaviour);
    }

    private static void BindScript(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Entity { Bits = entityBits };
        behaviour.Entity = new EntityRef(entity);
        behaviour.BindDimensionalTransform(entity);
        ManagedComponentStore.Track(behaviour);
    }

    /// <summary>Swaps event buffers, drains input callbacks, and ticks continuations.</summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_swap_events")]
    public static void SwapEvents()
    {
        Guard(nameof(SwapEvents), 0, InvokeSwapEvents);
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
