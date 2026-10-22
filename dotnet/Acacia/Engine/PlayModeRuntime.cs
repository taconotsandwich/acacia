using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Play mode lifecycle manager. Creates managed script instances
/// from an entity-script buffer and returns GCHandle + metadata so that Rust
/// can create ManagedScriptStore entries and drive dispatch through systems.rs.
///
/// Unlike the old ScriptBridge.EnterPlay/EditorTick/ExitPlay path, this does
/// NOT drive lifecycle callbacks directly -- Rust's ScriptDispatcher does that
/// via the existing per-callback function pointers in ScriptBridge.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class PlayModeRuntime
{
    /// <summary>
    /// Tracks all instances owned by play mode so they can be torn down.
    /// </summary>
    private static readonly HashSet<ulong> ActiveGCHandles = new();
    private static readonly object ActiveGCHandlesGate = new();
    private static readonly Dictionary<nint, EnterResponseOwnership> EnterResponses = new();
    private static readonly Dictionary<ulong, EnterResponseRecordOwner> EnterResponseRecords = new();
    internal static Action<ulong>? FreeGCHandleForTests;

    private sealed class EnterResponseOwnership
    {
        internal EnterResponseOwnership(ulong[] handles)
        {
            Handles = handles;
            Pending = new bool[handles.Length];
            Array.Fill(Pending, true);
        }

        internal ulong[] Handles { get; }
        internal bool[] Pending { get; }
    }

    private readonly record struct EnterResponseRecordOwner(
        EnterResponseOwnership Response,
        int Index);

    internal static void TrackGCHandle(ulong gcHandle)
    {
        if (gcHandle == 0)
            throw new ArgumentOutOfRangeException(nameof(gcHandle));

        lock (ActiveGCHandlesGate)
        {
            ActiveGCHandles.Add(gcHandle);
        }
    }

    internal static void UntrackGCHandle(ulong gcHandle)
    {
        lock (ActiveGCHandlesGate)
        {
            ActiveGCHandles.Remove(gcHandle);
            MarkResponseRecordReleased(gcHandle);
        }
    }

    internal static void ReleaseOwnedGCHandle(ulong gcHandle)
    {
        if (!TryTakeGCHandleOwnership(gcHandle))
            return;

        ReleaseTakenGCHandle(gcHandle, null);
    }

    internal static void ReleaseDispatchedGCHandle(
        ulong gcHandle,
        AcaciaScript? behaviour)
    {
        if (!TryTakeGCHandleOwnership(gcHandle))
            return;

        ReleaseTakenGCHandle(gcHandle, behaviour);
    }

    private static bool TryTakeGCHandleOwnership(ulong gcHandle)
    {
        if (gcHandle == 0)
            return false;

        lock (ActiveGCHandlesGate)
        {
            bool removed = ActiveGCHandles.Remove(gcHandle);
            MarkResponseRecordReleased(gcHandle);
            return removed;
        }
    }

    private static void MarkResponseRecordReleased(ulong gcHandle)
    {
        if (!EnterResponseRecords.Remove(
                gcHandle,
                out EnterResponseRecordOwner owner))
        {
            return;
        }

        owner.Response.Pending[owner.Index] = false;
    }

    private static void ReleaseTakenGCHandle(
        ulong gcHandle,
        AcaciaScript? knownBehaviour)
    {
        AcaciaScript? behaviour = knownBehaviour;
        if (behaviour is null)
        {
            TryBestEffort(() => behaviour = MarshalHelper.GetBehaviour(gcHandle));
        }

        if (behaviour is not null)
        {
            TryBestEffort(behaviour.DeactivateLifecycleForRelease);
            TryBestEffort(behaviour.UnbindAttachment);
        }

        TryBestEffort(() =>
            (FreeGCHandleForTests ?? MarshalHelper.Free)(gcHandle));
    }

    private static void TryBestEffort(Action action)
    {
        try
        {
            action();
        }
        catch
        {
        }
    }

    private static void RegisterEnterResponse(nint response, IReadOnlyList<ulong> handles)
    {
        if (response == 0)
            return;

        var ownership = new EnterResponseOwnership(handles.ToArray());
        lock (ActiveGCHandlesGate)
        {
            EnterResponses.Add(response, ownership);
            for (int index = 0; index < ownership.Handles.Length; index++)
            {
                EnterResponseRecords.Add(
                    ownership.Handles[index],
                    new EnterResponseRecordOwner(ownership, index));
            }
        }
    }

    internal static int ActiveGCHandleCount
    {
        get
        {
            lock (ActiveGCHandlesGate)
            {
                return ActiveGCHandles.Count;
            }
        }
    }

    /// <summary>
    /// Enter play mode. Reads a packed buffer of entity-script pairs, creates
    /// managed AcaciaScript instances via ScriptFactory, allocates GCHandles,
    /// and writes a response buffer that Rust uses to create ManagedScriptStore entries.
    ///
    /// Input buffer format (per entry):
    ///   entity_bits: u64 LE
    ///   name_len: u16 LE
    ///   name: utf8[name_len]
    ///   field_payload_len: u32 LE
    ///   field_payload: bytes[field_payload_len] (native side resolves this into managed-script field storage)
    ///
    /// Output buffer format (per entry, 32 bytes each):
    ///   entity_bits: u64 LE
    ///   type_id: u64 LE
    ///   gc_handle: u64 LE
    ///   callback_mask: u16 LE
    ///   _pad: u8[6]
    ///
    /// Returns the number of successfully created instances.
    /// outBufPtr receives a pointer to the response buffer (caller must free via managed_play_free).
    /// outBufLen receives the byte length of the response buffer.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_play_enter")]
    public static int Enter(nint bufPtr, int bufLen, nint outBufPtrPtr, nint outBufLenPtr)
    {
        return InvokeEnter(bufPtr, bufLen, outBufPtrPtr, outBufLenPtr);
    }

    public static int InvokeEnter(nint bufPtr, int bufLen, nint outBufPtrPtr, nint outBufLenPtr)
    {
        var ownedHandles = new List<ulong>();
        nint responseBuf = 0;
        try
        {
            if (bufLen < 0)
                throw new ArgumentOutOfRangeException(nameof(bufLen));
            if (bufLen > 0 && bufPtr == 0)
                throw new ArgumentNullException(nameof(bufPtr));

            ScriptRuntime.TryLoadFieldMap();

            // Read after the commit above, so the inventory reflects the
            // registration set this play session actually runs on.
            var quarantined = ScriptQuarantine.QuarantinedScriptNames();

            var entries = new List<(ulong entityBits, ulong typeId, ulong gcHandle, ushort callbackMask)>();

            unsafe
            {
                byte* ptr = (byte*)bufPtr;
                int offset = 0;

                while (offset < bufLen)
                {
                    if (bufLen - offset < 10)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: entity/name header requires 10 bytes");
                    }
                    ulong entityBits = *(ulong*)(ptr + offset);
                    offset += 8;
                    ushort nameLen = *(ushort*)(ptr + offset);
                    offset += 2;

                    if (nameLen > bufLen - offset)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: script name requires {nameLen} bytes");
                    }

                    var scriptName = System.Text.Encoding.UTF8.GetString(ptr + offset, nameLen);
                    offset += nameLen;

                    if (bufLen - offset < 4)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: field length requires 4 bytes");
                    }
                    uint fieldPayloadLen = *(uint*)(ptr + offset);
                    offset += 4;
                    int fieldLen = checked((int)fieldPayloadLen);

                    if (fieldLen > bufLen - offset)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: field payload requires {fieldLen} bytes");
                    }

                    offset += fieldLen;

                    // A quarantined type has no engine registration, so creating
                    // its instance would answer with a script type id the engine
                    // cannot resolve. Omit it and let the record take the
                    // recoverable missing-factory route instead.
                    if (quarantined.Contains(scriptName))
                    {
                        Console.Error.WriteLine(
                            $"[Acacia] PlayModeRuntime.Enter: script '{scriptName}' is quarantined by the engine, skipping");
                        continue;
                    }

                    if (!ScriptRuntime.TryCreateScriptByName(
                        scriptName,
                        out ulong typeId,
                        out ushort mask,
                        out AcaciaScript? behaviour))
                    {
                        Console.Error.WriteLine(
                            $"[Acacia] PlayModeRuntime.Enter: no registered script factory named '{scriptName}', skipping");
                        continue;
                    }
                    if (behaviour == null) continue;

                    // Bind entity. A dimensional script on a node lacking the
                    // matching transform throws here; contain it per script so a
                    // single offender cannot abort the whole attach batch.
                    var entity = new Entity { Bits = entityBits };
                    if (!TryBindScriptForAttach(behaviour, entity, scriptName))
                        continue;

                    // Allocate GCHandle.
                    ulong gcHandle = MarshalHelper.Alloc(behaviour);
                    TrackGCHandle(gcHandle);
                    ownedHandles.Add(gcHandle);

                    entries.Add((entityBits, typeId, gcHandle, mask));
                }
            }

            // Write response buffer: 32 bytes per entry.
            int responseSize = entries.Count * 32;
            responseBuf = Marshal.AllocHGlobal(responseSize);

            unsafe
            {
                byte* rp = (byte*)responseBuf;
                for (int i = 0; i < entries.Count; i++)
                {
                    var (entityBits, typeId, gcHandle, mask) = entries[i];
                    int off = i * 32;
                    *(ulong*)(rp + off) = entityBits;
                    *(ulong*)(rp + off + 8) = typeId;
                    *(ulong*)(rp + off + 16) = gcHandle;
                    *(ushort*)(rp + off + 24) = mask;
                    // Zero padding bytes.
                    for (int j = 26; j < 32; j++)
                        *(rp + off + j) = 0;
                }
            }

            RegisterEnterResponse(responseBuf, ownedHandles);

            unsafe
            {
                *(nint*)outBufPtrPtr = responseBuf;
                *(int*)outBufLenPtr = responseSize;
            }

            responseBuf = 0;
            return entries.Count;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[Acacia] PlayModeRuntime.Enter failed: {ex}");
            if (responseBuf != 0)
            {
                InvokeFree(responseBuf);
                responseBuf = 0;
            }
            foreach (ulong gcHandle in ownedHandles)
                ReleaseOwnedGCHandle(gcHandle);
            unsafe
            {
                *(nint*)outBufPtrPtr = 0;
                *(int*)outBufLenPtr = 0;
            }
            return -1;
        }
    }

    /// <summary>
    /// Bind a single script's entity and dimensional transform for play-mode
    /// attach, containing any failure to that one script.
    ///
    /// <see cref="AcaciaScript.BindDimensionalTransform"/> throws when a
    /// dimensional script (<see cref="AcaciaScript2D"/> / <see cref="AcaciaScript3D"/>)
    /// sits on a node lacking the matching transform. The throw is correct, but
    /// its blast radius is not: it must skip and report that script only, never
    /// abort the rest of the attach batch.
    ///
    /// Returns true if the script bound and may be attached, false if it threw
    /// and should be skipped. Factored out as an internal method so the
    /// containment can be exercised in managed-only tests.
    /// </summary>
    internal static bool TryBindScriptForAttach(AcaciaScript behaviour, Entity entity, string scriptName)
    {
        try
        {
            behaviour.Entity = new EntityRef(entity);
            behaviour.BindDimensionalTransform(entity);
            return true;
        }
        catch (Exception ex)
        {
            TryBestEffort(behaviour.UnbindAttachment);
            Console.Error.WriteLine(
                $"[Acacia] Skipping script '{scriptName}' on entity {entity.Bits:X}: failed to bind during play enter: {ex}");
            return false;
        }
    }

}

internal static class ManagedServiceStartGate
{
    private enum GateState
    {
        Inactive,
        Active,
        Opening,
        Closing,
    }

    private static readonly object Gate = new();
    private static GateState s_state;
    private static int s_activeAdmissions;
    private static ulong s_transitionEpoch;

    internal static IDisposable Enter()
    {
        lock (Gate)
        {
            if (s_state is GateState.Opening or GateState.Closing)
            {
                throw new InvalidOperationException(
                    "Managed service registration is blocked during play administration.");
            }
            checked
            {
                s_activeAdmissions++;
            }
        }
        return new Admission();
    }

    internal static void BlockAndWait()
    {
        lock (Gate)
        {
            checked
            {
                s_transitionEpoch++;
            }
            s_state = GateState.Closing;
#if ACACIA_BROWSER
            if (s_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play shutdown.");
            }
#else
            while (s_activeAdmissions != 0)
                Monitor.Wait(Gate);
#endif
        }
    }

    internal static void BeginGeneration(Func<bool> canBegin, Action beginSubsystems)
    {
        ArgumentNullException.ThrowIfNull(canBegin);
        ArgumentNullException.ThrowIfNull(beginSubsystems);
        ulong transition;
        lock (Gate)
        {
            if (s_state == GateState.Opening)
            {
                throw new InvalidOperationException(
                    "A managed play generation transition is already in progress.");
            }
            checked
            {
                transition = ++s_transitionEpoch;
            }
            s_state = GateState.Opening;
#if ACACIA_BROWSER
            if (s_activeAdmissions != 0)
            {
                s_state = GateState.Closing;
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play startup.");
            }
#else
            while (s_activeAdmissions != 0)
                Monitor.Wait(Gate);
#endif
        }

        bool accepted;
        try
        {
            accepted = canBegin();
        }
        catch
        {
            lock (Gate)
            {
                if (s_transitionEpoch == transition && s_state == GateState.Opening)
                    s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
            }
            throw;
        }

        lock (Gate)
        {
            if (s_transitionEpoch != transition || s_state != GateState.Opening)
            {
                throw new InvalidOperationException(
                    "Managed play generation activation was superseded by shutdown.");
            }
            if (!accepted)
            {
                s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw new InvalidOperationException(
                    "A managed play generation cannot adopt pre-existing service ownership.");
            }
            try
            {
                beginSubsystems();
                s_state = GateState.Active;
            }
            catch
            {
                s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw;
            }
            Monitor.PulseAll(Gate);
        }
    }

    internal static bool IsActive
    {
        get { lock (Gate) return s_state == GateState.Active; }
    }

    internal static bool IsBlockedForTests
    {
        get
        {
            lock (Gate)
                return s_state is GateState.Opening or GateState.Closing;
        }
    }

    internal static void ResetForTests()
    {
        lock (Gate)
        {
            if (s_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission cannot reset while operations are active.");
            }
            checked
            {
                s_transitionEpoch++;
            }
            s_state = GateState.Inactive;
            Monitor.PulseAll(Gate);
        }
    }

    private sealed class Admission : IDisposable
    {
        private int _released;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _released, 1) != 0)
                return;
            lock (Gate)
            {
                s_activeAdmissions--;
                if (s_activeAdmissions == 0)
                    Monitor.PulseAll(Gate);
            }
        }
    }
}
