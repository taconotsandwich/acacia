using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.CompilerServices;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
using static System.Buffers.Binary.BinaryPrimitives;
#endif

namespace Acacia.Engine;

internal static partial class ScriptDispatchPacket
{
    private static void ValidateNestedTail(
        ScriptPacketHeader header,
        int expectedOffset,
        int expectedLength,
        string operation
    )
    {
        if (
            header.PayloadOffset != checked((uint)expectedOffset)
            || header.PayloadLength != checked((uint)expectedLength)
        )
        {
            throw new InvalidDataException($"{operation} payload must cover the canonical whole nested tail.");
        }
    }

    private static Exception? DispatchControl(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        switch (control.Kind)
        {
            case ScriptDispatchControlKind.InvokeMethod:
                return DispatchMethod(packet, control);
            case ScriptDispatchControlKind.BeginFrame:
                ScriptBridge.InvokeBeginScriptFrame();
                return null;
            case ScriptDispatchControlKind.EndFrame:
                ScriptBridge.InvokeEndScriptFrame();
                return null;
            case ScriptDispatchControlKind.PumpEvents:
                return InvokeManagedEntry(nameof(ScriptBridge.InvokeSwapEvents), 0, SwapEventsCallback);
            case ScriptDispatchControlKind.FixedUpdateWaits:
                return InvokeWaits(
                    Phase.FixedUpdate,
                    nameof(ScriptBridge.InvokeFixedUpdateWaits),
                    FixedUpdateWaitsCallback
                );
            case ScriptDispatchControlKind.EndOfFrameWaits:
                return InvokeWaits(
                    Phase.EndOfFrame,
                    nameof(ScriptBridge.InvokeEndOfFrameWaits),
                    EndOfFrameWaitsCallback
                );
            case ScriptDispatchControlKind.InputProviders:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
                return InvokeManagedEntry(nameof(ScriptBridge.InvokeInputProviders), 0, InputProvidersCallback);
#else
                throw new InvalidDataException("Input provider dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.InputFixedStep:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
                return InvokeManagedEntry(nameof(ScriptBridge.InvokeInputFixedStep), 0, InputFixedStepCallback);
#else
                throw new InvalidDataException("Input fixed-step dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.EntityDestroyed:
                ScriptBridge.InvokeEntityDestroyed(control.ContextEntityBits);
                return null;
            case ScriptDispatchControlKind.BindAttachment:
                return DispatchAttachments(packet, control);
            case ScriptDispatchControlKind.RetireReferences:
                DrainRetirements(packet, control);
                return null;
            case ScriptDispatchControlKind.ReleaseGCHandles:
                ReleaseGCHandles(packet, control);
                return null;
        }

        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchLifecycleEntrySize,
            "dispatch lifecycle entries"
        );
        int entryCount = checked((int)control.EntryCount);
        Exception? firstFatal = null;
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchLifecycleEntry entry = ScriptPacketWire.ReadDispatchLifecycleEntry(
                entryBytes[(index * ScriptPacketWire.DispatchLifecycleEntrySize)..]
            );
            Exception? fatal = control.Kind switch
            {
                ScriptDispatchControlKind.Awake => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeAwake),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    AwakeCallback
                ),
                ScriptDispatchControlKind.Enable => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeEnable),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    EnableCallback
                ),
                ScriptDispatchControlKind.Disable => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeDisable),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    DisableCallback
                ),
                ScriptDispatchControlKind.Destroy => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeDestroy),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    DestroyCallback
                ),
                ScriptDispatchControlKind.ApplicationQuit => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationQuit),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationQuitCallback
                ),
                ScriptDispatchControlKind.ApplicationFocusGained => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationFocusGained),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationFocusGainedCallback
                ),
                ScriptDispatchControlKind.ApplicationFocusLost => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationFocusLost),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationFocusLostCallback
                ),
                ScriptDispatchControlKind.ApplicationSuspended => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationSuspended),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationSuspendedCallback
                ),
                ScriptDispatchControlKind.ApplicationResumed => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationResumed),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationResumedCallback
                ),
                ScriptDispatchControlKind.LowMemory => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeLowMemory),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    LowMemoryCallback
                ),
                _ => throw new InvalidDataException("Lifecycle entry belongs to a non-lifecycle control."),
            };
            if (fatal is null)
                continue;
            if (control.Kind != ScriptDispatchControlKind.Destroy)
                return fatal;
            firstFatal ??= fatal;
        }
        return firstFatal;
    }

    private static Exception? DispatchAttachments(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchAttachmentEntrySize,
            "dispatch attachment entries"
        );
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchAttachmentEntry entry = ScriptPacketWire.ReadDispatchAttachmentEntry(
                entryBytes[(index * ScriptPacketWire.DispatchAttachmentEntrySize)..]
            );
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeBindAttachment),
                entry.GcHandle,
                new AttachmentInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.TypeId,
                    entry.AttachmentIdentity,
                    entry.Enabled,
                    entry.FixedBlob
                ),
                BindAttachmentCallback
            );
            if (fatal is not null)
                return fatal;
        }
        return null;
    }

    private static void DrainRetirements(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.RetirementIdentitySize,
            "dispatch retirement entries"
        );
        int entryCount = checked((int)control.EntryCount);
        var identities = new ScriptRetirementIdentityRecord[entryCount];
        for (int index = 0; index < entryCount; index++)
        {
            identities[index] = ScriptPacketWire.ReadRetirementIdentity(
                entryBytes[(index * ScriptPacketWire.RetirementIdentitySize)..]
            );
        }
        ScriptReferenceHandleRegistry.RetireBatch(identities, control.ContextEntityBits);
    }

    private static Exception? InvokeEntry<TState>(
        string operation,
        ScriptDispatchPhaseEntry entry,
        TState state,
        Action<TState> callback
    ) => InvokeManagedEntry(operation, entry.GcHandle, state, callback);

    private static Exception? InvokeManagedEntry(string operation, ulong gcHandle, Action callback)
    {
        BeginOverlayScope();
        return ScriptBridge.GuardForDispatchPacket(operation, gcHandle, callback);
    }

    private static void BeginOverlayScope()
    {
        if (OverlayBeginForTests is { } begin)
            begin();
        else
            NativeMethods.acacia_script_overlay_begin();
    }

    private static void EndOverlayScope()
    {
        if (OverlayEndForTests is { } end)
            end();
        else
            NativeMethods.acacia_script_overlay_end();
    }

    private static Exception? InvokeManagedEntry<TState>(
        string operation,
        ulong gcHandle,
        TState state,
        Action<TState> callback
    )
    {
        BeginOverlayScope();
        return ScriptBridge.GuardForDispatchPacket(operation, gcHandle, state, callback);
    }

    /// <summary>
    /// Resumes the scripts that wait for <paramref name="phase"/>. With none there is no
    /// callback, so the outside writes a callback's end takes in stay for the next script.
    /// </summary>
    private static Exception? InvokeWaits(Phase phase, string name, Action callback) =>
        ContinuationScheduler.HasWaits(phase) ? InvokeManagedEntry(name, 0, callback) : null;

    private static void ReleaseGCHandles(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> handles = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            8,
            "GC handle releases"
        );
        for (int offset = 0; offset < handles.Length; offset += 8)
            MarshalHelper.Free(BinaryPrimitives.ReadUInt64LittleEndian(handles[offset..]));
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
    private static Exception? DispatchUIEvent(ReadOnlySpan<byte> payload, out uint outcome)
    {
        if (payload.Length < 8)
            throw new InvalidDataException("Truncated UI dispatch batch.");
        outcome = ReadUInt32LittleEndian(payload);
        int count = checked((int)ReadUInt32LittleEndian(payload[4..]));
        int actionOffset = checked(8 + 16 * count);
        if ((outcome & ~7U) != 0 || count == 0 || actionOffset > payload.Length)
            throw new InvalidDataException("Invalid UI dispatch batch.");
        ReadOnlySpan<byte> actionBytes = payload[actionOffset..];
        if (actionBytes.Length < UI.UIEventCodec.HeaderSize)
            throw new InvalidDataException("Truncated UI dispatch action.");
        UI.UIEvent evt = UI.UIEventCodec.Read(actionBytes);
        for (int i = 0; i < count; i++)
        {
            var call = payload[(8 + 16 * i)..];
            ulong handle = ReadUInt64LittleEndian(call);
            uint passive = ReadUInt32LittleEndian(call[8..]);
            uint once = ReadUInt32LittleEndian(call[12..]);
            if (handle == 0 || passive > 1 || once > 1)
                throw new InvalidDataException("Invalid UI listener delivery.");
            // The handle names the delegate the listener's slot owns; native
            // code releases it when the slot drops, never during its call.
            if ((outcome & UI.UIEvent.Immediate) != 0 || MarshalHelper.GetTarget(handle) is not UI.UIListener listener)
                continue;
            evt.BeginDispatch(passive != 0, outcome);
            Exception? fatal = InvokeManagedEntry("UI event listener", 0, () => listener(evt));
            outcome = evt.Outcome;
            if (fatal is not null)
                return fatal;
        }
        return null;
    }
#endif

    private static uint WriteResponse(
        Span<byte> packet,
        DispatchIdentity identity,
        ScriptPacketStatus status,
        bool fatal,
        string? message,
        uint? uiOutcome = null
    )
    {
        packet.Clear();
        int detailLength = 0;
        if (status != ScriptPacketStatus.Ok)
        {
            string detail = string.IsNullOrEmpty(message) ? status.ToString() : message;
            int maximum = Math.Min(ScriptPacketWire.MaxUtf8Bytes, packet.Length - ScriptPacketWire.HeaderSize);
            detailLength = EncodeDetail(detail, packet[ScriptPacketWire.HeaderSize..], maximum);
            if (detailLength == 0)
                detailLength = EncodeDetail(status.ToString(), packet[ScriptPacketWire.HeaderSize..], maximum);
        }
        if (status == ScriptPacketStatus.Ok && uiOutcome is uint word)
        {
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(packet[ScriptPacketWire.HeaderSize..], word);
            detailLength = sizeof(uint);
        }
        uint usedBytes = checked((uint)(ScriptPacketWire.HeaderSize + detailLength));
        ScriptPacketFlags flags = ScriptPacketFlags.Response;
        if (fatal)
            flags |= ScriptPacketFlags.Fatal;
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                identity.Opcode,
                flags,
                status,
                usedBytes,
                usedBytes,
                0,
                0,
                detailLength == 0 ? 0U : checked((uint)ScriptPacketWire.HeaderSize),
                checked((uint)detailLength),
                identity.RequestId,
                0,
                identity.StorageEpoch
            )
        );
        return (uint)status;
    }

    private static int EncodeDetail(string detail, Span<byte> destination, int maximum)
    {
        if (maximum <= 0)
            return 0;
        int characters = detail.Length;
        while (characters > 0)
        {
            try
            {
                int bytes = RuntimeReferenceGuards.StrictUtf8.GetByteCount(detail.AsSpan(0, characters));
                if (bytes <= maximum)
                    return RuntimeReferenceGuards.StrictUtf8.GetBytes(detail.AsSpan(0, characters), destination);
            }
            catch (EncoderFallbackException)
            {
                return 0;
            }
            characters--;
            if (characters > 0 && char.IsHighSurrogate(detail[characters - 1]))
                characters--;
        }
        return 0;
    }

    private readonly record struct LifecycleInvocation(ulong GcHandle, ulong EntityBits);

    private readonly record struct AttachmentInvocation(
        ulong GcHandle,
        ulong EntityBits,
        ulong TypeId,
        ulong AttachmentIdentity,
        byte Enabled,
        ScriptFixedBlob FixedBlob
    );

    private readonly record struct PhaseInvocation(
        ulong GcHandle,
        ulong EntityBits,
        float DeltaSeconds,
        ScriptFixedBlob FixedBlob
    );

    private readonly record struct DispatchIdentity(ScriptPacketOpcode Opcode, ulong RequestId, ulong StorageEpoch)
    {
        internal static DispatchIdentity ReadBestEffort(ReadOnlySpan<byte> packet)
        {
            ushort rawOpcode = BinaryPrimitives.ReadUInt16LittleEndian(packet[8..]);
            ScriptPacketOpcode opcode =
                rawOpcode == (ushort)ScriptPacketOpcode.DispatchPhase
                    ? ScriptPacketOpcode.DispatchPhase
                    : ScriptPacketOpcode.DispatchControl;
            ulong requestId = BinaryPrimitives.ReadUInt64LittleEndian(packet[40..]);
            ulong storageEpoch = BinaryPrimitives.ReadUInt64LittleEndian(packet[56..]);
            return new DispatchIdentity(
                opcode,
                requestId == 0 ? 1UL : requestId,
                storageEpoch == 0 ? 1UL : storageEpoch
            );
        }
    }
}
