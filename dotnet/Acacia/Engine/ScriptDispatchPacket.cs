using System.Buffers;
using System.Buffers.Binary;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal static partial class ScriptDispatchPacket
{
    [ThreadStatic]
    internal static Action? OverlayBeginForTests;

    [ThreadStatic]
    internal static Action? OverlayEndForTests;

    // The shared pool hands its arrays back to the runtime when a garbage collection finds memory
    // under pressure, so the next phase would allocate one sized by its script count. This pool
    // keeps what it has handed out for as long as the process runs.
    private static readonly ArrayPool<ScriptDispatchPhaseEntry> PhaseEntryPool =
        ArrayPool<ScriptDispatchPhaseEntry>.Create();
    private static readonly Action SwapEventsCallback = ScriptBridge.InvokeSwapEvents;
    private static readonly Action FixedUpdateWaitsCallback = ScriptBridge.InvokeFixedUpdateWaits;
    private static readonly Action EndOfFrameWaitsCallback = ScriptBridge.InvokeEndOfFrameWaits;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    private static readonly Action InputProvidersCallback = ScriptBridge.InvokeInputProviders;
    private static readonly Action InputFixedStepCallback = ScriptBridge.InvokeInputFixedStep;
#endif
    private static readonly Action<LifecycleInvocation> AwakeCallback = static state =>
        ScriptBridge.InvokeAwake(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> EnableCallback = static state =>
        ScriptBridge.InvokeEnable(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> DisableCallback = static state =>
        ScriptBridge.InvokeDisable(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> DestroyCallback = static state =>
        ScriptBridge.InvokeDestroy(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> StartCallback = static state =>
        ScriptBridge.InvokeStart(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationQuitCallback = static state =>
        ScriptBridge.InvokeApplicationQuit(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationFocusGainedCallback = static state =>
        ScriptBridge.InvokeApplicationFocusGained(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationFocusLostCallback = static state =>
        ScriptBridge.InvokeApplicationFocusLost(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationSuspendedCallback = static state =>
        ScriptBridge.InvokeApplicationSuspended(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationResumedCallback = static state =>
        ScriptBridge.InvokeApplicationResumed(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> LowMemoryCallback = static state =>
        ScriptBridge.InvokeLowMemory(state.GcHandle, state.EntityBits);
    private static readonly Action<AttachmentInvocation> BindAttachmentCallback = static state =>
        ScriptBridge.InvokeBindAttachment(
            state.GcHandle,
            state.EntityBits,
            state.TypeId,
            state.AttachmentIdentity,
            state.Enabled,
            state.FixedBlob
        );
    private static readonly Action<PhaseInvocation> UpdateCallback = static state =>
        ScriptBridge.InvokeUpdate(state.GcHandle, state.EntityBits, state.DeltaSeconds, state.FixedBlob);
    private static readonly Action<PhaseInvocation> FixedUpdateCallback = static state =>
        ScriptBridge.InvokeFixedUpdate(state.GcHandle, state.EntityBits, state.DeltaSeconds, state.FixedBlob);
    private static readonly Action<PhaseInvocation> LateUpdateCallback = static state =>
        ScriptBridge.InvokeLateUpdate(state.GcHandle, state.EntityBits, state.DeltaSeconds, state.FixedBlob);

    internal static unsafe uint Invoke(nint packetPtr, uint packetLen)
    {
        if (
            packetPtr == 0
            || packetLen <= ScriptPacketWire.HeaderSize
            || packetLen > ScriptPacketWire.MaxPacketBytes
            || packetLen > int.MaxValue
        )
        {
            return (uint)ScriptPacketStatus.InvalidPacket;
        }

        var packet = new Span<byte>((void*)packetPtr, checked((int)packetLen));
        DispatchIdentity identity = DispatchIdentity.ReadBestEffort(packet);
        try
        {
            try
            {
                ScriptPacketHeader header = ScriptPacketWire.ReadHeader(packet);
                identity = new DispatchIdentity(header.Opcode, header.RequestId, header.StorageEpoch);
                ValidateRequest(header);

                Exception? fatal;
                uint? uiOutcome = null;
                // Fields the packet's callbacks wrote in place publish once, at its end.
                ScriptOwnerCache.BeginFixedFieldPublishDeferral();
                try
                {
                    fatal = header.Opcode switch
                    {
                        ScriptPacketOpcode.DispatchPhase => DispatchPhase(packet, header),
                        ScriptPacketOpcode.DispatchControl => DispatchControls(packet, header, out uiOutcome),
                        _ => throw new InvalidDataException(
                            "Reverse managed dispatch only accepts phase or control packets."
                        ),
                    };
                }
                finally
                {
                    ScriptOwnerCache.EndFixedFieldPublishDeferral();
                }
                if (fatal is not null)
                {
                    return WriteResponse(packet, identity, ScriptPacketStatus.FatalManaged, fatal: true, fatal.Message);
                }
                return WriteResponse(packet, identity, ScriptPacketStatus.Ok, fatal: false, null, uiOutcome);
            }
            finally
            {
                EndOverlayScope();
            }
        }
        catch (Exception error) when (error is IScriptDispatchFatal or EngineAccessException)
        {
            return WriteResponse(packet, identity, ScriptPacketStatus.FatalManaged, fatal: true, error.Message);
        }
        catch (InvalidDataException error)
        {
            return WriteResponse(packet, identity, ScriptPacketStatus.InvalidPacket, fatal: false, error.Message);
        }
        catch (Exception error)
        {
            return WriteResponse(
                packet,
                identity,
                ScriptPacketStatus.Internal,
                fatal: true,
                $"Managed reverse dispatch failed: {error.Message}"
            );
        }
    }

    private static void ValidateRequest(ScriptPacketHeader header)
    {
        if (
            header.Opcode is not (ScriptPacketOpcode.DispatchPhase or ScriptPacketOpcode.DispatchControl)
            || header.Flags != ScriptPacketFlags.None
            || header.Status != ScriptPacketStatus.Ok
            || header.RequiredBytes != 0
            || header.TransactionId != 0
            || header.RequestId == 0
            || header.StorageEpoch == 0
        )
        {
            throw new InvalidDataException("Reverse managed dispatch request header is not canonical.");
        }
    }

    private static Exception? DispatchPhase(Span<byte> capacity, ScriptPacketHeader header)
    {
        ReadOnlySpan<byte> packet = capacity[..checked((int)header.UsedBytes)];
        if (header.RecordCount != 1 || header.RecordsOffset != ScriptPacketWire.HeaderSize)
            throw new InvalidDataException("DISPATCH_PHASE requires one top-level phase record.");
        ScriptDispatchPhaseRecord phase = ScriptPacketWire.ReadDispatchPhase(packet[ScriptPacketWire.HeaderSize..]);
        int entryCount = checked((int)phase.EntryCount);
        ScriptDispatchPhaseEntry[] rented = PhaseEntryPool.Rent(entryCount);
        try
        {
            return DispatchPhaseEntries(header, packet, phase, rented.AsSpan(0, entryCount));
        }
        finally
        {
            PhaseEntryPool.Return(rented);
        }
    }

    private static Exception? DispatchPhaseEntries(
        ScriptPacketHeader header,
        ReadOnlySpan<byte> packet,
        ScriptDispatchPhaseRecord phase,
        Span<ScriptDispatchPhaseEntry> entries
    )
    {
        ScriptPacketWire.ReadDispatchPhaseEntries(packet, phase, entries);
        int expectedEntriesOffset =
            entries.Length == 0
                ? 0
                : ScriptPacketWire.Align8(ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize);
        if (phase.EntriesOffset != checked((uint)expectedEntriesOffset))
            throw new InvalidDataException("DISPATCH_PHASE entries are not at the canonical packet-relative offset.");
        int expectedUsed =
            entries.Length == 0
                ? ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize
                : checked(expectedEntriesOffset + entries.Length * ScriptPacketWire.DispatchPhaseEntrySize);
        if (header.UsedBytes != checked((uint)expectedUsed))
            throw new InvalidDataException("DISPATCH_PHASE has overlapping or trailing packet ranges.");
        ValidateNestedTail(
            header,
            expectedEntriesOffset,
            entries.Length * ScriptPacketWire.DispatchPhaseEntrySize,
            "DISPATCH_PHASE"
        );
        ScriptOwnerCache.ObserveStorageEpoch(header.StorageEpoch, reset: false);

        EntityFrameCache.Begin();
        TransformFrameCache.BeginPhase();
        try
        {
            Exception? fatal = null;
            if (phase.Phase == ScriptDispatchPhase.Update)
            {
                foreach (ScriptDispatchPhaseEntry entry in entries)
                {
                    if ((entry.Flags & ScriptDispatchEntryFlags.Start) == 0)
                        continue;
                    fatal = InvokeEntry(
                        nameof(ScriptBridge.InvokeStart),
                        entry,
                        new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                        StartCallback
                    );
                    if (fatal is not null)
                        break;
                }
            }

            if (fatal is null)
            {
                foreach (ScriptDispatchPhaseEntry entry in entries)
                {
                    if ((entry.Flags & ScriptDispatchEntryFlags.Invoke) == 0)
                        continue;
                    fatal = phase.Phase switch
                    {
                        ScriptDispatchPhase.Update => InvokeEntry(
                            nameof(ScriptBridge.InvokeUpdate),
                            entry,
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds, entry.FixedBlob),
                            UpdateCallback
                        ),
                        ScriptDispatchPhase.FixedUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeFixedUpdate),
                            entry,
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds, entry.FixedBlob),
                            FixedUpdateCallback
                        ),
                        ScriptDispatchPhase.LateUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeLateUpdate),
                            entry,
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds, entry.FixedBlob),
                            LateUpdateCallback
                        ),
                        _ => throw new InvalidDataException("DISPATCH_PHASE names an unknown phase."),
                    };
                    if (fatal is not null)
                        break;
                }
            }
            return ScriptBridge.CompleteTransformPhase(fatal);
        }
        catch
        {
            TransformFrameCache.Discard();
            throw;
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    private static Exception? DispatchControls(Span<byte> capacity, ScriptPacketHeader header, out uint? uiOutcome)
    {
        uiOutcome = null;
        ReadOnlySpan<byte> packet = capacity[..checked((int)header.UsedBytes)];
        if (
            header.RecordCount == 0
            || header.RecordCount > ScriptPacketWire.MaxPhaseEntries
            || header.RecordsOffset != ScriptPacketWire.HeaderSize
        )
            throw new InvalidDataException("DISPATCH_CONTROL requires top-level control records.");
        ReadOnlySpan<byte> controlBytes = ScriptPacketWire.SliceRecords(
            packet,
            header.RecordsOffset,
            header.RecordCount,
            ScriptPacketWire.DispatchControlSize,
            "dispatch controls"
        );
        int controlCount = checked((int)header.RecordCount);
        var controls = new ScriptDispatchControlRecord[controlCount];
        int cursor = ScriptPacketWire.Align8(
            checked(ScriptPacketWire.HeaderSize + controlCount * ScriptPacketWire.DispatchControlSize)
        );
        int nestedTailOffset = cursor;
        bool hasNestedTail = false;
        ulong dispatchSerial = 0;
        ReadOnlySpan<byte> uiPayload = default;
        for (int index = 0; index < controlCount; index++)
        {
            ScriptDispatchControlRecord control = ScriptPacketWire.ReadDispatchControl(
                controlBytes[(index * ScriptPacketWire.DispatchControlSize)..]
            );
            ValidateControlAvailability(control.Kind);
            controls[index] = control;
            if (dispatchSerial == 0)
                dispatchSerial = control.DispatchSerial;
            else if (control.DispatchSerial != dispatchSerial)
                throw new InvalidDataException("Dispatch controls do not share one dispatch serial.");
            int entrySize = DispatchControlEntrySize(control.Kind);
            if (entrySize == 0)
            {
                if (control.EntriesOffset != 0 || control.EntryCount != 0)
                    throw new InvalidDataException("Empty dispatch control carries entries.");
            }
            else
            {
                hasNestedTail = true;
                if (control.EntriesOffset != checked((uint)cursor))
                    throw new InvalidDataException("Dispatch control entries are not canonically packed.");
                cursor = ScriptPacketWire.Align8(checked(cursor + checked((int)control.EntryCount) * entrySize));
                if (control.Kind == ScriptDispatchControlKind.InvokeMethod)
                    cursor = ValidateMethodArguments(packet, control, cursor);
                else if (control.Kind == ScriptDispatchControlKind.DispatchUIEvent)
                {
                    if (controlCount != 1)
                        throw new InvalidDataException("A UI event must be the only dispatch control.");
                    int entry = checked((int)control.EntriesOffset);
                    int length = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(packet[entry..]));
                    if (length == 0 || BinaryPrimitives.ReadUInt32LittleEndian(packet[(entry + 4)..]) != 0)
                        throw new InvalidDataException("Invalid UI event dispatch payload.");
                    uiPayload = packet.Slice(cursor, length);
                    int padded = ScriptPacketWire.Align8(checked(cursor + length));
                    if (packet.Slice(cursor + length, padded - cursor - length).ContainsAnyExcept((byte)0))
                        throw new InvalidDataException("UI event dispatch padding must be zero.");
                    cursor = padded;
                }
                else
                    ValidateFlatControlEntries(packet, control, entrySize);
            }
        }
        if (header.UsedBytes != checked((uint)cursor))
            throw new InvalidDataException("DISPATCH_CONTROL has overlapping or trailing packet ranges.");
        ValidateNestedTail(
            header,
            hasNestedTail ? nestedTailOffset : 0,
            hasNestedTail ? cursor - nestedTailOffset : 0,
            "DISPATCH_CONTROL"
        );
        ScriptOwnerCache.ObserveStorageEpoch(header.StorageEpoch, reset: false);

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
        if (!uiPayload.IsEmpty)
        {
            Exception? fatal = DispatchUIEvent(uiPayload, out uint outcome);
            uiOutcome = outcome;
            return fatal;
        }
#endif

        Exception? firstFatal = null;
        for (int index = 0; index < controls.Length; index++)
        {
            if (firstFatal is not null && controls[index].Kind != ScriptDispatchControlKind.Destroy)
            {
                continue;
            }
            Exception? fatal = DispatchControl(packet, controls[index]);
            if (fatal is null)
                continue;
            if (controls[index].Kind is not (ScriptDispatchControlKind.Disable or ScriptDispatchControlKind.Destroy))
            {
                return fatal;
            }
            firstFatal ??= fatal;
        }
        return firstFatal;
    }

    private static void ValidateControlAvailability(ScriptDispatchControlKind kind)
    {
#if ACACIA_ENGINE_PACKAGE_FILTERED && !ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        if (kind is ScriptDispatchControlKind.InputFixedStep or ScriptDispatchControlKind.InputProviders)
            throw new InvalidDataException("Input fixed-step dispatch is unavailable in this managed build.");
#endif
    }

    private static int DispatchControlEntrySize(ScriptDispatchControlKind kind) =>
        kind switch
        {
            ScriptDispatchControlKind.DispatchUIEvent or ScriptDispatchControlKind.ReleaseGCHandles => 8,
            ScriptDispatchControlKind.InvokeMethod => ScriptPacketWire.DispatchMethodEntrySize,
            ScriptDispatchControlKind.BindAttachment => ScriptPacketWire.DispatchAttachmentEntrySize,
            ScriptDispatchControlKind.Awake
            or ScriptDispatchControlKind.Enable
            or ScriptDispatchControlKind.Disable
            or ScriptDispatchControlKind.Destroy
            or ScriptDispatchControlKind.ApplicationQuit
            or ScriptDispatchControlKind.ApplicationFocusGained
            or ScriptDispatchControlKind.ApplicationFocusLost
            or ScriptDispatchControlKind.ApplicationSuspended
            or ScriptDispatchControlKind.ApplicationResumed
            or ScriptDispatchControlKind.LowMemory => ScriptPacketWire.DispatchLifecycleEntrySize,
            ScriptDispatchControlKind.RetireReferences => ScriptPacketWire.RetirementIdentitySize,
            _ => 0,
        };

    private static void ValidateFlatControlEntries(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control,
        int entrySize
    )
    {
        ReadOnlySpan<byte> entries = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            entrySize,
            "dispatch control entries"
        );
        int entryCount = checked((int)control.EntryCount);
        switch (control.Kind)
        {
            case ScriptDispatchControlKind.ReleaseGCHandles:
                for (int index = 0; index < entryCount; index++)
                {
                    if (BinaryPrimitives.ReadUInt64LittleEndian(entries[(index * 8)..]) == 0)
                        throw new InvalidDataException("GC handle release names the null handle.");
                }
                return;
            case ScriptDispatchControlKind.BindAttachment:
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptPacketWire.ReadDispatchAttachmentEntry(
                        entries[(index * ScriptPacketWire.DispatchAttachmentEntrySize)..]
                    );
                }
                return;
            case ScriptDispatchControlKind.Awake:
            case ScriptDispatchControlKind.Enable:
            case ScriptDispatchControlKind.Disable:
            case ScriptDispatchControlKind.Destroy:
            case ScriptDispatchControlKind.ApplicationQuit:
            case ScriptDispatchControlKind.ApplicationFocusGained:
            case ScriptDispatchControlKind.ApplicationFocusLost:
            case ScriptDispatchControlKind.ApplicationSuspended:
            case ScriptDispatchControlKind.ApplicationResumed:
            case ScriptDispatchControlKind.LowMemory:
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptPacketWire.ReadDispatchLifecycleEntry(
                        entries[(index * ScriptPacketWire.DispatchLifecycleEntrySize)..]
                    );
                }
                return;
            case ScriptDispatchControlKind.RetireReferences:
                var owners = new HashSet<(ulong, ulong, ulong, ulong)>();
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptRetirementIdentityRecord retirement = ScriptPacketWire.ReadRetirementIdentity(
                        entries[(index * ScriptPacketWire.RetirementIdentitySize)..]
                    );
                    if (
                        retirement.TableOwnerId == 0
                        || retirement.ReferenceId == 0
                        || retirement.ReferenceId > ReferenceAttachment.MaxReferenceId
                        || retirement.TypeId == 0
                        || retirement.LayoutId == 0
                    )
                    {
                        throw new InvalidDataException(
                            "Dispatch retirement entry contains an incomplete exact identity."
                        );
                    }
                    if (
                        !owners.Add(
                            (retirement.TableOwnerId, retirement.ReferenceId, retirement.TypeId, retirement.LayoutId)
                        )
                    )
                    {
                        throw new InvalidDataException("Dispatch retirement entries contain a duplicate exact owner.");
                    }
                    try
                    {
                        ScriptReferenceHandleRegistry.ValidateRetirement(retirement, control.ContextEntityBits);
                    }
                    catch (ScriptDispatchFatalException)
                    {
                        throw;
                    }
                    catch (Exception error)
                    {
                        throw new ScriptDispatchFatalException(
                            "Managed retirement preflight violated exact ownership invariants.",
                            error
                        );
                    }
                }
                return;
            default:
                throw new InvalidDataException("Nonempty dispatch control uses an unsupported entry schema.");
        }
    }

    private static int ValidateMethodArguments(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control,
        int cursor
    )
    {
        if (control.EntryCount != 1)
            throw new InvalidDataException("Method control must contain exactly one invocation.");
        ScriptDispatchMethodEntry entry = ScriptPacketWire.ReadDispatchMethodEntry(
            packet[checked((int)control.EntriesOffset)..]
        );
        if (entry.ArgumentsLength == 0)
            return cursor;
        if (entry.ArgumentsOffset != checked((uint)cursor))
            throw new InvalidDataException("Method arguments must immediately follow the target record.");
        if (entry.ArgumentsLength > (uint)(packet.Length - cursor))
            throw new InvalidDataException("Method arguments exceed the packet boundary.");
        int end = checked(cursor + (int)entry.ArgumentsLength);
        int alignedEnd = ScriptPacketWire.Align8(end);
        if (alignedEnd > packet.Length)
            throw new InvalidDataException("Method argument padding exceeds the packet boundary.");
        _ = packet.Slice(cursor, checked(alignedEnd - cursor));
        foreach (byte padding in packet[end..alignedEnd])
            if (padding != 0)
                throw new InvalidDataException("Method argument padding must be zero.");
        return alignedEnd;
    }

    private static Exception? DispatchMethod(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        ScriptDispatchMethodEntry entry = ScriptPacketWire.ReadDispatchMethodEntry(
            packet[checked((int)control.EntriesOffset)..]
        );
        byte[] arguments =
            entry.ArgumentsLength == 0
                ? Array.Empty<byte>()
                : packet.Slice(checked((int)entry.ArgumentsOffset), checked((int)entry.ArgumentsLength)).ToArray();
        return InvokeManagedEntry(
            nameof(ScriptBridge.InvokeMethod),
            entry.GcHandle,
            new MethodInvocation(entry, arguments),
            static call => ScriptBridge.InvokeMethod(call.Entry, call.Arguments)
        );
    }

    private readonly record struct MethodInvocation(ScriptDispatchMethodEntry Entry, byte[] Arguments);
}
