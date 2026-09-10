using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Bridge between the Rust dispatcher and managed script instances.
/// These methods are called from Rust via function pointers.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class ScriptBridge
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
        => GuardForDispatchPacketCore(
            operation,
            gcHandle,
            new GuardedCallback(body));

    internal static Exception? GuardForDispatchPacket<TState>(
        string operation,
        ulong gcHandle,
        TState state,
        Action<TState> body)
        => GuardForDispatchPacketCore(
            operation,
            gcHandle,
            new GuardedCallback<TState>(body, state));

    private static Exception? GuardForDispatchPacketCore<TCallback>(
        string operation,
        ulong gcHandle,
        TCallback callback)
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

}
