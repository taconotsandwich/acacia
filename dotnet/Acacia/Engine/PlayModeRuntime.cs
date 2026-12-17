using System.Buffers;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;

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
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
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

    private readonly record struct EnterResponseRecordOwner(EnterResponseOwnership Response, int Index);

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

    internal static void ReleaseDispatchedGCHandle(ulong gcHandle, AcaciaScript? behaviour)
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
        if (!EnterResponseRecords.Remove(gcHandle, out EnterResponseRecordOwner owner))
        {
            return;
        }

        owner.Response.Pending[owner.Index] = false;
    }

    private static void ReleaseTakenGCHandle(ulong gcHandle, AcaciaScript? knownBehaviour)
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

        TryBestEffort(() => (FreeGCHandleForTests ?? MarshalHelper.Free)(gcHandle));
    }

    private static void TryBestEffort(Action action)
    {
        try
        {
            action();
        }
        catch { }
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
                EnterResponseRecords.Add(ownership.Handles[index], new EnterResponseRecordOwner(ownership, index));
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
                            $"managed play-enter request is truncated at byte {offset}: entity/name header requires 10 "
                                + "bytes"
                        );
                    }
                    ulong entityBits = *(ulong*)(ptr + offset);
                    offset += 8;
                    ushort nameLen = *(ushort*)(ptr + offset);
                    offset += 2;

                    if (nameLen > bufLen - offset)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: script name requires {nameLen} "
                                + "bytes"
                        );
                    }

                    var scriptName = System.Text.Encoding.UTF8.GetString(ptr + offset, nameLen);
                    offset += nameLen;

                    if (bufLen - offset < 4)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: field length requires 4 bytes"
                        );
                    }
                    uint fieldPayloadLen = *(uint*)(ptr + offset);
                    offset += 4;
                    int fieldLen = checked((int)fieldPayloadLen);

                    if (fieldLen > bufLen - offset)
                    {
                        throw new System.IO.InvalidDataException(
                            $"managed play-enter request is truncated at byte {offset}: field payload requires "
                                + $"{fieldLen} bytes"
                        );
                    }

                    offset += fieldLen;

                    // A quarantined type has no engine registration, so creating
                    // its instance would answer with a script type id the engine
                    // cannot resolve. Omit it and let the record take the
                    // recoverable missing-factory route instead.
                    if (quarantined.Contains(scriptName))
                    {
                        Console.Error.WriteLine(
                            $"[Acacia] PlayModeRuntime.Enter: script '{scriptName}' is quarantined by the engine, "
                                + "skipping"
                        );
                        continue;
                    }

                    if (
                        !ScriptRuntime.TryCreateScriptByName(
                            scriptName,
                            out ulong typeId,
                            out ushort mask,
                            out AcaciaScript? behaviour
                        )
                    )
                    {
                        Console.Error.WriteLine(
                            $"[Acacia] PlayModeRuntime.Enter: no registered script factory named '{scriptName}', "
                                + "skipping"
                        );
                        continue;
                    }
                    if (behaviour == null)
                        continue;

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
                $"[Acacia] Skipping script '{scriptName}' on entity {entity.Bits:X}: failed to bind during play enter: "
                    + $"{ex}"
            );
            return false;
        }
    }

    private const int FfiMetricsSnapshotLimit = 16 * 1024 * 1024;

    [ThreadStatic]
    private static byte[]? _ffiMetricsSnapshot;

    /// <summary>Copies one bounded FFI call metrics snapshot; no script callback runs.</summary>
    [UnmanagedCallersOnly]
    public static int ReadFfiMetrics(nint destination, int capacity, int reset) =>
        InvokeReadFfiMetrics(destination, capacity, reset != 0);

    /// <summary>Toggles managed FFI call metric collection without invoking scripts.</summary>
    [UnmanagedCallersOnly]
    public static int SetFfiMetricsEnabled(int enabled) => InvokeSetFfiMetricsEnabled(enabled != 0);

    /// <summary>Clears accumulated managed FFI call counters.</summary>
    [UnmanagedCallersOnly]
    public static int ResetFfiMetrics() => InvokeResetFfiMetrics();

    internal static int InvokeSetFfiMetricsEnabled(bool enabled)
    {
        try
        {
            FfiCallProfiler.SetEnabled(enabled);
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    internal static int InvokeResetFfiMetrics()
    {
        try
        {
            FfiCallProfiler.Reset();
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    internal static unsafe int InvokeReadFfiMetrics(nint destination, int capacity, bool reset)
    {
        try
        {
            if (capacity < 0)
                throw new ArgumentOutOfRangeException(nameof(capacity));
            if (destination == 0)
            {
                if (capacity != 0)
                    throw new ArgumentException("A null destination requires zero capacity.");
                _ffiMetricsSnapshot = null;
                var buffer = new ArrayBufferWriter<byte>();
                IReadOnlyList<FfiCallMetric> metrics = FfiCallProfiler.Capture(reset);
                using (var writer = new Utf8JsonWriter(buffer))
                {
                    writer.WriteStartObject();
                    writer.WriteBoolean("available", true);
                    writer.WriteBoolean("enabled", FfiCallProfiler.Enabled);
                    writer.WriteStartArray("metrics");
                    foreach (FfiCallMetric metric in metrics)
                    {
                        writer.WriteStartObject();
                        writer.WriteString("group", metric.Group);
                        writer.WriteString("mode", metric.Mode.ToString());
                        writer.WriteString("name", metric.Name);
                        writer.WriteNumber("count", metric.Count);
                        writer.WriteNumber("totalUs", metric.TotalTime.TotalMicroseconds);
                        writer.WriteNumber("maxUs", metric.MaxTime.TotalMicroseconds);
                        writer.WriteEndObject();
                        if (writer.BytesCommitted + writer.BytesPending > FfiMetricsSnapshotLimit)
                            throw new InvalidOperationException("FFI metrics snapshot is too large.");
                    }
                    writer.WriteEndArray();
                    writer.WriteEndObject();
                }
                if (buffer.WrittenCount > FfiMetricsSnapshotLimit)
                    throw new InvalidOperationException("FFI metrics snapshot is too large.");
                _ffiMetricsSnapshot = buffer.WrittenSpan.ToArray();
                return _ffiMetricsSnapshot.Length;
            }
            byte[] snapshot = _ffiMetricsSnapshot ?? throw new InvalidOperationException("No FFI metrics snapshot.");
            if (capacity < snapshot.Length)
                return snapshot.Length;
            snapshot.AsSpan().CopyTo(new Span<byte>((void*)destination, snapshot.Length));
            _ffiMetricsSnapshot = null;
            return snapshot.Length;
        }
        catch
        {
            _ffiMetricsSnapshot = null;
            return -1;
        }
    }
}
