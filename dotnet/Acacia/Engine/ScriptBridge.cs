using System.ComponentModel;
using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Bridge between the Rust dispatcher and managed script instances.
/// These methods are called from Rust via function pointers.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class ScriptBridge
{
    [UnmanagedCallersOnly(EntryPoint = "managed_script_dispatch_packet")]
    public static uint DispatchPacket(nint packetPtr, uint packetLen) => InvokeDispatchPacket(packetPtr, packetLen);

    public static uint InvokeDispatchPacket(nint packetPtr, uint packetLen) =>
        ScriptDispatchPacket.Invoke(packetPtr, packetLen);

    private readonly record struct FrameFlushHook(Action Flush, Action? Discard);

    private static readonly object FrameFlushLock = new();
    private static FrameFlushHook[] _frameFlushHooks = Array.Empty<FrameFlushHook>();

    internal static void RegisterFrameFlush(Action flush, Action? discard = null)
    {
        ArgumentNullException.ThrowIfNull(flush);
        lock (FrameFlushLock)
        {
            foreach (FrameFlushHook existing in _frameFlushHooks)
            {
                if (existing.Flush == flush)
                    return;
            }

            var next = new FrameFlushHook[_frameFlushHooks.Length + 1];
            Array.Copy(_frameFlushHooks, next, _frameFlushHooks.Length);
            next[_frameFlushHooks.Length] = new FrameFlushHook(flush, discard);
            Volatile.Write(ref _frameFlushHooks, next);
        }
    }

    private static void FlushFrameCallbacks()
    {
        FrameFlushHook[] hooks = Volatile.Read(ref _frameFlushHooks);
        for (int i = 0; i < hooks.Length; i++)
        {
            try
            {
                hooks[i].Flush();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[Acacia] Frame flush callback threw and was contained: {ex}");
            }
        }
    }

    private static void DiscardFrameCallbacks()
    {
        FrameFlushHook[] hooks = Volatile.Read(ref _frameFlushHooks);
        for (int i = 0; i < hooks.Length; i++)
        {
            Action? discard = hooks[i].Discard;
            if (discard is null)
                continue;
            try
            {
                discard();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[Acacia] Frame discard callback threw and was contained: {ex}");
            }
        }
    }

    public static void InvokeBeginScriptFrame()
    {
        EntityFrameCache.Begin();
    }

    public static void InvokeEndScriptFrame()
    {
        EntityFrameCache.End();
        FlushFrameCallbacks();
    }

    // Test/runtime integrations need the resolved clock even when no managed
    // Update or FixedUpdate script exists to populate callback-local Time fields.
    public static (float FrameDelta, float FixedDelta) ReadRuntimeClock() =>
        (NativeMethods.acacia_time_get_delta_time(), NativeMethods.acacia_time_get_fixed_delta_time());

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
            ContainCallbackFault(
                $"[Acacia] Script callback '{operation}' (gcHandle {gcHandle:X}) threw and was contained: {ex}",
                operation,
                gcHandle,
                ex
            );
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
                ContainCallbackFault(
                    $"[Acacia] Script callback '{operation}' field flush threw and was contained: {ex}",
                    operation,
                    gcHandle,
                    ex
                );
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
                callbackSucceeded = false;
                EntityFrameCache.Discard();
                TransformFrameCache.Discard();
                ContainCallbackFault(
                    $"[Acacia] Script callback '{operation}' transform flush threw and was contained: {ex}",
                    operation,
                    gcHandle,
                    ex
                );
            }
            if (callbackSucceeded && !fatal)
                FlushFrameCallbacks();
            else
                DiscardFrameCallbacks();
        }
        return fatal;
    }

    /// <summary>
    /// Raised for each script callback exception the guards contain, on the thread that
    /// ran the callback, with the callback's operation and GC handle. The guards run
    /// inside native crossings, so a handler must not throw.
    /// </summary>
    internal static event Action<string, ulong, Exception>? CallbackFaultContained;

    private static void ContainCallbackFault(string log, string operation, ulong gcHandle, Exception error)
    {
        Console.Error.WriteLine(log);
        CallbackFaultContained?.Invoke(operation, gcHandle, error);
    }

    internal static Exception? GuardForDispatchPacket(string operation, ulong gcHandle, Action body) =>
        GuardForDispatchPacketCore(operation, gcHandle, new GuardedCallback(body));

    internal static Exception? GuardForDispatchPacket<TState>(
        string operation,
        ulong gcHandle,
        TState state,
        Action<TState> body
    ) => GuardForDispatchPacketCore(operation, gcHandle, new GuardedCallback<TState>(body, state));

    private static Exception? GuardForDispatchPacketCore<TCallback>(
        string operation,
        ulong gcHandle,
        TCallback callback
    )
        where TCallback : struct, IGuardedCallback
    {
        ScriptThread.MarkCurrent();
        Exception? fatal = null;
        var callbackSucceeded = false;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        try
        {
            EntityFrameCache.Begin();
            TransformFrameCache.Begin();
            callback.Invoke();
            callbackSucceeded = true;
        }
        catch (Exception error) when (IsDispatchFatal(error))
        {
            fatal = error;
        }
        catch (Exception error)
        {
            ContainCallbackFault(
                $"[Acacia] Script callback '{operation}' (gcHandle {gcHandle:X}) threw and was contained: {error}",
                operation,
                gcHandle,
                error
            );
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
                    ContainCallbackFault(
                        $"[Acacia] Script callback '{operation}' field flush threw and was contained: {error}",
                        operation,
                        gcHandle,
                        error
                    );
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
                callbackSucceeded = false;
                EntityFrameCache.Discard();
                TransformFrameCache.Discard();
                if (IsDispatchFatal(error))
                {
                    fatal ??= error;
                }
                else
                {
                    ContainCallbackFault(
                        $"[Acacia] Script callback '{operation}' transform flush threw and was contained: {error}",
                        operation,
                        gcHandle,
                        error
                    );
                }
            }
            if (callbackSucceeded && fatal is null)
                FlushFrameCallbacks();
            else
                DiscardFrameCallbacks();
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
                    $"[Acacia] Managed phase transform flush failed after a fatal callback: {error}"
                );
                return fatal;
            }
            if (IsDispatchFatal(error))
                return error;
            Console.Error.WriteLine($"[Acacia] Managed phase transform flush threw and was contained: {error}");
        }
        return fatal;
    }

    private interface IGuardedCallback
    {
        void Invoke();
    }

    private readonly struct GuardedCallback : IGuardedCallback
    {
        private readonly Action _body;

        internal GuardedCallback(Action body)
        {
            ArgumentNullException.ThrowIfNull(body);
            _body = body;
        }

        public void Invoke() => _body();
    }

    private readonly struct GuardedCallback<TState> : IGuardedCallback
    {
        private readonly Action<TState> _body;
        private readonly TState _state;

        internal GuardedCallback(Action<TState> body, TState state)
        {
            ArgumentNullException.ThrowIfNull(body);
            _body = body;
            _state = state;
        }

        public void Invoke() => _body(_state);
    }

    public static bool IsDispatchFatal(Exception error) =>
        error is EngineAccessException or IScriptDispatchFatal || error is ScriptPacketException { Fatal: true };

    private static AcaciaScript RequireBehaviour(ulong gcHandle, string operation)
    {
        try
        {
            return MarshalHelper.GetBehaviour(gcHandle)
                ?? throw new ScriptDispatchFatalException(
                    $"Script callback '{operation}' could not resolve exact GCHandle 0x{gcHandle:X}."
                );
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                $"Script callback '{operation}' could not validate exact GCHandle 0x{gcHandle:X}.",
                error
            );
        }
    }

    internal static void InvokeBindAttachment(
        ulong gcHandle,
        ulong entityBits,
        ulong scriptTypeId,
        ulong attachmentIdentity,
        byte enabled,
        ScriptFixedBlob fixedBlob = default
    )
    {
        if (gcHandle == 0 || entityBits == 0 || scriptTypeId == 0 || attachmentIdentity == 0)
        {
            throw new ScriptDispatchFatalException("Script attachment binding contains a reserved zero identity.");
        }
        if (enabled > 1)
            throw new ScriptDispatchFatalException("Script attachment enabled state is not canonical.");

        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeBindAttachment));
        PlayModeRuntime.TrackGCHandle(gcHandle);
        ulong actualTypeId = behaviour.ScriptTypeId;
        if (actualTypeId != scriptTypeId)
        {
            throw new ScriptDispatchFatalException(
                $"Script attachment type mismatch: dispatch type 0x{scriptTypeId:X}, managed type 0x{actualTypeId:X}."
            );
        }

        try
        {
            behaviour.BindAttachment(new Entity(entityBits), attachmentIdentity, enabled != 0, fixedBlob);
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                "Script attachment binding failed before lifecycle dispatch.",
                error
            );
        }
    }

    public static void InvokeAwake(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeAwake));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IAwake)script).Awake());
    }

    public static void InvokeEnable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeEnable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryActivateLifecycle() && behaviour is IOnEnable enable)
            InvokeAsCurrent(behaviour, enable, static script => script.OnEnable());
    }

    public static void InvokeDisable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeDisable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryDeactivateLifecycle() && behaviour is IOnDisable disable)
            InvokeAsCurrent(behaviour, disable, static script => script.OnDisable());
    }

    public static void InvokeStart(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeStart));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IStart)script).Start());
    }

    internal static void InvokeUpdate(ulong gcHandle, ulong entityBits, float deltaTime, ScriptFixedBlob fixedBlob)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.Update;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((IUpdate)script).Update());
    }

    internal static void InvokeFixedUpdate(
        ulong gcHandle,
        ulong entityBits,
        float fixedDeltaTime,
        ScriptFixedBlob fixedBlob
    )
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeFixedUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.FixedUpdate;
        Time.FixedDeltaTime = fixedDeltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((IFixedUpdate)script).FixedUpdate());
    }

    internal static void InvokeLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime, ScriptFixedBlob fixedBlob)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeLateUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.LateUpdate;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((ILateUpdate)script).LateUpdate());
    }

    public static void InvokeApplicationQuit(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationQuit));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IOnApplicationQuit)script).OnApplicationQuit());
    }

    public static void InvokeApplicationFocusGained(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationFocusGained));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script =>
            ((IOnApplicationFocusGained)script).OnApplicationFocusGained()
        );
    }

    public static void InvokeApplicationFocusLost(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationFocusLost));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script =>
            ((IOnApplicationFocusLost)script).OnApplicationFocusLost()
        );
    }

    public static void InvokeApplicationSuspended(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationSuspended));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script =>
            ((IOnApplicationSuspended)script).OnApplicationSuspended()
        );
    }

    public static void InvokeApplicationResumed(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationResumed));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IOnApplicationResumed)script).OnApplicationResumed());
    }

    public static void InvokeLowMemory(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeLowMemory));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IOnLowMemory)script).OnLowMemory());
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
                InvokeAsCurrent(behaviour, destroy, static script => script.OnDestroy());
            }
        }
        finally
        {
            try
            {
                behaviour?.DeferOwnerCacheEviction();
            }
            finally
            {
                PlayModeRuntime.ReleaseDispatchedGCHandle(gcHandle, behaviour);
            }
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
                Events.RemoveEntity(entityBits);
            }
            finally
            {
                try
                {
                    ScriptOwnerCache.EvictEntity(entityBits);
                }
                finally
                {
                    NativeComponentCache.RemoveEntity(new Entity(entityBits));
                }
            }
        }
    }

    private static void InvokeAsCurrent<TState>(AcaciaScript behaviour, TState state, Action<TState> callback)
    {
        AcaciaScript? previous = AcaciaScript.Current;
        AcaciaScript.Current = behaviour;
        try
        {
            callback(state);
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

        var entity = new Entity(entityBits);
        ulong boundEntityBits = behaviour.Entity.Bits;
        if (boundEntityBits == 0)
        {
            behaviour.Entity = entity;
            return;
        }
        if (boundEntityBits != entityBits)
        {
            throw new ScriptDispatchFatalException(
                $"Script callback entity mismatch: bound 0x{boundEntityBits:X}, dispatched 0x{entityBits:X}."
            );
        }
    }

    internal static void InvokeMethod(ScriptDispatchMethodEntry entry, byte[] arguments)
    {
        AcaciaScript behaviour = RequireBehaviour(entry.GcHandle, nameof(InvokeMethod));
        BindScript(behaviour, entry.EntityBits);
        if (behaviour.ScriptTypeId != entry.TypeId || behaviour.AttachmentIdentity != entry.AttachmentIdentity)
            throw new ScriptDispatchFatalException("Method dispatch targets a stale script attachment.");
        if (behaviour is not IGeneratedScriptMethods methods)
            throw new ScriptDispatchFatalException("Script has no generated method dispatcher.");
        InvokeAsCurrent(behaviour, (methods, entry.MethodId, arguments), static call =>
            call.methods.InvokeScriptMethod(call.MethodId, call.arguments)
        );
    }

    // ExecutionContext carries this ownership through async methods. Registering
    // an engine awaiter captures the scope token without changing its scheduler.
    public static IDisposable BeginContinuationScope(CancellationToken cancellationToken) =>
        ScriptContinuationScope.Enter(cancellationToken);
}
