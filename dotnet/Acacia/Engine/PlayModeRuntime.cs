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
public static class PlayModeRuntime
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
    ///   field_toml_len: u32 LE
    ///   field_toml: utf8[field_toml_len] (native side resolves this into managed-script field storage)
    ///
    /// Output buffer format (per entry, 32 bytes each):
    ///   entity_bits: u64 LE
    ///   type_id: u64 LE
    ///   gc_handle: u64 LE
    ///   callback_mask: u8
    ///   _pad: u8[7]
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
            ScriptRuntime.TryLoadFieldMap();

            var entries = new List<(ulong entityBits, ulong typeId, ulong gcHandle, byte callbackMask)>();

            unsafe
            {
                byte* ptr = (byte*)bufPtr;
                int offset = 0;

                while (offset + 14 <= bufLen)
                {
                    ulong entityBits = *(ulong*)(ptr + offset);
                    offset += 8;
                    ushort nameLen = *(ushort*)(ptr + offset);
                    offset += 2;

                    if (offset + nameLen > bufLen) break;

                    var scriptName = System.Text.Encoding.UTF8.GetString(ptr + offset, nameLen);
                    offset += nameLen;

                    if (offset + 4 > bufLen) break;
                    uint fieldTomlLen = *(uint*)(ptr + offset);
                    offset += 4;
                    int fieldLen = checked((int)fieldTomlLen);

                    if (offset + fieldLen > bufLen) break;

                    offset += fieldLen;

                    if (!ScriptRuntime.TryCreateScriptByName(
                        scriptName,
                        out ulong typeId,
                        out byte mask,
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
                    *(rp + off + 24) = mask;
                    // Zero padding bytes.
                    for (int j = 25; j < 32; j++)
                        *(rp + off + j) = 0;
                }
            }

            RegisterEnterResponse(responseBuf, ownedHandles);

            unsafe
            {
                *(nint*)outBufPtrPtr = responseBuf;
                *(int*)outBufLenPtr = responseSize;
            }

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

    /// <summary>
    /// Exit play mode. Frees all GCHandles still owned by play mode.
    /// Lifecycle teardown (OnDisable, OnDestroy) is handled by Rust through
    /// the ScriptDispatcher before calling this.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_play_exit")]
    public static void Exit()
    {
        InvokeExit();
    }

    public static void InvokeExit()
    {
        ulong[] handles;
        lock (ActiveGCHandlesGate)
        {
            handles = ActiveGCHandles.ToArray();
        }

        foreach (ulong handle in handles)
            ReleaseOwnedGCHandle(handle);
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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER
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
