using System.Buffers;

namespace Acacia.Engine;

internal static partial class ScriptDispatchPacket
{
    [ThreadStatic]
    internal static Action? OverlayBeginForTests;
    [ThreadStatic]
    internal static Action? OverlayEndForTests;
    private static readonly Action SwapEventsCallback = ScriptBridge.InvokeSwapEvents;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    private static readonly Action InputProvidersCallback = ScriptBridge.InvokeInputProviders;
    private static readonly Action InputFixedStepCallback = ScriptBridge.InvokeInputFixedStep;
#endif
    private static readonly Action<LifecycleInvocation> AwakeCallback =
        static state => ScriptBridge.InvokeAwake(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> EnableCallback =
        static state => ScriptBridge.InvokeEnable(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> DisableCallback =
        static state => ScriptBridge.InvokeDisable(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> DestroyCallback =
        static state => ScriptBridge.InvokeDestroy(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> StartCallback =
        static state => ScriptBridge.InvokeStart(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationQuitCallback =
        static state => ScriptBridge.InvokeApplicationQuit(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationFocusGainedCallback =
        static state => ScriptBridge.InvokeApplicationFocusGained(state.GcHandle, state.EntityBits);
    private static readonly Action<LifecycleInvocation> ApplicationFocusLostCallback =
        static state => ScriptBridge.InvokeApplicationFocusLost(state.GcHandle, state.EntityBits);
    private static readonly Action<AttachmentInvocation> BindAttachmentCallback =
        static state => ScriptBridge.InvokeBindAttachment(
            state.GcHandle,
            state.EntityBits,
            state.TypeId,
            state.AttachmentIdentity,
            state.Enabled);
    private static readonly Action<PhaseInvocation> UpdateCallback =
        static state => ScriptBridge.InvokeUpdate(
            state.GcHandle,
            state.EntityBits,
            state.DeltaSeconds,
            state.FixedBlob);
    private static readonly Action<PhaseInvocation> FixedUpdateCallback =
        static state => ScriptBridge.InvokeFixedUpdate(
            state.GcHandle,
            state.EntityBits,
            state.DeltaSeconds,
            state.FixedBlob);
    private static readonly Action<PhaseInvocation> LateUpdateCallback =
        static state => ScriptBridge.InvokeLateUpdate(
            state.GcHandle,
            state.EntityBits,
            state.DeltaSeconds,
            state.FixedBlob);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    private static readonly Action<Collision3DInvocation> Collision3DCallback =
        static state => ScriptBridge.InvokeCollision3D(
            state.GcHandle,
            state.EntityBits,
            state.OtherEntityBits,
            state.Kind,
            state.Contacts,
            state.TotalImpulse);
    private static readonly Action<TriggerInvocation> Trigger3DCallback =
        static state => ScriptBridge.InvokeTrigger3D(
            state.GcHandle,
            state.EntityBits,
            state.OtherEntityBits,
            state.Kind);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    private static readonly Action<Collision2DInvocation> Collision2DCallback =
        static state => ScriptBridge.InvokeCollision2D(
            state.GcHandle,
            state.EntityBits,
            state.OtherEntityBits,
            state.Kind,
            state.Contacts,
            state.TotalNormalImpulse,
            state.TotalTangentImpulse);
    private static readonly Action<TriggerInvocation> Trigger2DCallback =
        static state => ScriptBridge.InvokeTrigger2D(
            state.GcHandle,
            state.EntityBits,
            state.OtherEntityBits,
            state.Kind);
#endif

    internal static unsafe uint Invoke(nint packetPtr, uint packetLen)
    {
        if (packetPtr == 0 || packetLen <= ScriptPacketWire.HeaderSize ||
            packetLen > ScriptPacketWire.MaxPacketBytes || packetLen > int.MaxValue)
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
                // Fields the packet's callbacks wrote in place publish once, at its end.
                ScriptOwnerCache.BeginFixedFieldPublishDeferral();
                try
                {
                    fatal = header.Opcode switch
                    {
                        ScriptPacketOpcode.DispatchPhase => DispatchPhase(packet, header),
                        ScriptPacketOpcode.DispatchControl => DispatchControls(packet, header),
                        _ => throw new InvalidDataException("Reverse managed dispatch only accepts phase or control packets."),
                    };
                }
                finally
                {
                    ScriptOwnerCache.EndFixedFieldPublishDeferral();
                }
                if (fatal is not null)
                {
                    return WriteResponse(
                        packet,
                        identity,
                        ScriptPacketStatus.FatalManaged,
                        fatal: true,
                        fatal.Message);
                }
                return WriteResponse(packet, identity, ScriptPacketStatus.Ok, fatal: false, null);
            }
            finally
            {
                EndOverlayScope();
            }
        }
        catch (Exception error) when (error is IScriptDispatchFatal or EngineAccessException)
        {
            return WriteResponse(
                packet,
                identity,
                ScriptPacketStatus.FatalManaged,
                fatal: true,
                error.Message);
        }
        catch (InvalidDataException error)
        {
            return WriteResponse(
                packet,
                identity,
                ScriptPacketStatus.InvalidPacket,
                fatal: false,
                error.Message);
        }
        catch (Exception error)
        {
            return WriteResponse(
                packet,
                identity,
                ScriptPacketStatus.Internal,
                fatal: true,
                $"Managed reverse dispatch failed: {error.Message}");
        }
    }

    private static void ValidateRequest(ScriptPacketHeader header)
    {
        if (header.Opcode is not (ScriptPacketOpcode.DispatchPhase or ScriptPacketOpcode.DispatchControl) ||
            header.Flags != ScriptPacketFlags.None || header.Status != ScriptPacketStatus.Ok ||
            header.RequiredBytes != 0 || header.TransactionId != 0 ||
            header.RequestId == 0 || header.StorageEpoch == 0)
        {
            throw new InvalidDataException("Reverse managed dispatch request header is not canonical.");
        }
    }

    private static Exception? DispatchPhase(
        Span<byte> capacity,
        ScriptPacketHeader header)
    {
        ReadOnlySpan<byte> packet = capacity[..checked((int)header.UsedBytes)];
        if (header.RecordCount != 1 || header.RecordsOffset != ScriptPacketWire.HeaderSize)
            throw new InvalidDataException("DISPATCH_PHASE requires one top-level phase record.");
        ScriptDispatchPhaseRecord phase = ScriptPacketWire.ReadDispatchPhase(
            packet[ScriptPacketWire.HeaderSize..]);
        int entryCount = checked((int)phase.EntryCount);
        ScriptDispatchPhaseEntry[] rented = ArrayPool<ScriptDispatchPhaseEntry>.Shared.Rent(entryCount);
        try
        {
            return DispatchPhaseEntries(header, packet, phase, rented.AsSpan(0, entryCount));
        }
        finally
        {
            ArrayPool<ScriptDispatchPhaseEntry>.Shared.Return(rented);
        }
    }

    private static Exception? DispatchPhaseEntries(
        ScriptPacketHeader header,
        ReadOnlySpan<byte> packet,
        ScriptDispatchPhaseRecord phase,
        Span<ScriptDispatchPhaseEntry> entries)
    {
        ScriptPacketWire.ReadDispatchPhaseEntries(packet, phase, entries);
        int expectedEntriesOffset = entries.Length == 0
            ? 0
            : ScriptPacketWire.Align8(ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize);
        if (phase.EntriesOffset != checked((uint)expectedEntriesOffset))
            throw new InvalidDataException("DISPATCH_PHASE entries are not at the canonical packet-relative offset.");
        int expectedUsed = entries.Length == 0
            ? ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize
            : checked(expectedEntriesOffset + entries.Length * ScriptPacketWire.DispatchPhaseEntrySize);
        if (header.UsedBytes != checked((uint)expectedUsed))
            throw new InvalidDataException("DISPATCH_PHASE has overlapping or trailing packet ranges.");
        ValidateNestedTail(
            header,
            expectedEntriesOffset,
            entries.Length * ScriptPacketWire.DispatchPhaseEntrySize,
            "DISPATCH_PHASE");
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
                        StartCallback);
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
                            new PhaseInvocation(
                                entry.GcHandle,
                                entry.EntityBits,
                                phase.DeltaSeconds,
                                entry.FixedBlob),
                            UpdateCallback),
                        ScriptDispatchPhase.FixedUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeFixedUpdate),
                            entry,
                            new PhaseInvocation(
                                entry.GcHandle,
                                entry.EntityBits,
                                phase.DeltaSeconds,
                                entry.FixedBlob),
                            FixedUpdateCallback),
                        ScriptDispatchPhase.LateUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeLateUpdate),
                            entry,
                            new PhaseInvocation(
                                entry.GcHandle,
                                entry.EntityBits,
                                phase.DeltaSeconds,
                                entry.FixedBlob),
                            LateUpdateCallback),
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

    private static Exception? DispatchControls(
        Span<byte> capacity,
        ScriptPacketHeader header)
    {
        ReadOnlySpan<byte> packet = capacity[..checked((int)header.UsedBytes)];
        if (header.RecordCount == 0 || header.RecordCount > ScriptPacketWire.MaxPhaseEntries ||
            header.RecordsOffset != ScriptPacketWire.HeaderSize)
            throw new InvalidDataException("DISPATCH_CONTROL requires top-level control records.");
        ReadOnlySpan<byte> controlBytes = ScriptPacketWire.SliceRecords(
            packet,
            header.RecordsOffset,
            header.RecordCount,
            ScriptPacketWire.DispatchControlSize,
            "dispatch controls");
        int controlCount = checked((int)header.RecordCount);
        var controls = new ScriptDispatchControlRecord[controlCount];
        int cursor = ScriptPacketWire.Align8(checked(
            ScriptPacketWire.HeaderSize +
            controlCount * ScriptPacketWire.DispatchControlSize));
        int nestedTailOffset = cursor;
        bool hasNestedTail = false;
        ulong aggregateContactCount = 0;
        ulong dispatchSerial = 0;
        for (int index = 0; index < controlCount; index++)
        {
            ScriptDispatchControlRecord control = ScriptPacketWire.ReadDispatchControl(
                controlBytes[(index * ScriptPacketWire.DispatchControlSize)..]);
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
                cursor = ScriptPacketWire.Align8(checked(
                    cursor + checked((int)control.EntryCount) * entrySize));
                if (control.Kind is ScriptDispatchControlKind.Collision3D or
                    ScriptDispatchControlKind.Collision2D)
                {
                    cursor = ValidateCollisionContacts(
                        packet,
                        control,
                        cursor,
                        ref aggregateContactCount);
                }
                else
                {
                    if (control.Kind == ScriptDispatchControlKind.InvokeMethod)
                        cursor = ValidateMethodArguments(packet, control, cursor);
                    else
                        ValidateFlatControlEntries(packet, control, entrySize);
                }
            }
        }
        if (header.UsedBytes != checked((uint)cursor))
            throw new InvalidDataException("DISPATCH_CONTROL has overlapping or trailing packet ranges.");
        ValidateNestedTail(
            header,
            hasNestedTail ? nestedTailOffset : 0,
            hasNestedTail ? cursor - nestedTailOffset : 0,
            "DISPATCH_CONTROL");
        ScriptOwnerCache.ObserveStorageEpoch(header.StorageEpoch, reset: false);

        Exception? firstFatal = null;
        for (int index = 0; index < controls.Length; index++)
        {
            if (firstFatal is not null &&
                controls[index].Kind != ScriptDispatchControlKind.Destroy)
            {
                continue;
            }
            Exception? fatal = DispatchControl(packet, controls[index]);
            if (fatal is null)
                continue;
            if (controls[index].Kind is not (
                ScriptDispatchControlKind.Disable or ScriptDispatchControlKind.Destroy))
            {
                return fatal;
            }
            firstFatal ??= fatal;
        }
        return firstFatal;
    }

    private static void ValidateControlAvailability(ScriptDispatchControlKind kind)
    {
#if ACACIA_ENGINE_PACKAGE_FILTERED && !ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
        if (kind is ScriptDispatchControlKind.Collision3D or ScriptDispatchControlKind.Trigger3D)
            throw new InvalidDataException("3D physics dispatch is unavailable in this managed build.");
#endif
#if ACACIA_ENGINE_PACKAGE_FILTERED && !ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
        if (kind is ScriptDispatchControlKind.Collision2D or ScriptDispatchControlKind.Trigger2D)
            throw new InvalidDataException("2D physics dispatch is unavailable in this managed build.");
#endif
#if ACACIA_ENGINE_PACKAGE_FILTERED && !ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        if (kind is ScriptDispatchControlKind.InputFixedStep or ScriptDispatchControlKind.InputProviders)
            throw new InvalidDataException("Input fixed-step dispatch is unavailable in this managed build.");
#endif
    }

    private static int DispatchControlEntrySize(ScriptDispatchControlKind kind) => kind switch
    {
        ScriptDispatchControlKind.InvokeMethod => ScriptPacketWire.DispatchMethodEntrySize,
        ScriptDispatchControlKind.BindAttachment => ScriptPacketWire.DispatchAttachmentEntrySize,
        ScriptDispatchControlKind.Awake or
        ScriptDispatchControlKind.Enable or
        ScriptDispatchControlKind.Disable or
        ScriptDispatchControlKind.Destroy or
        ScriptDispatchControlKind.ApplicationQuit or
        ScriptDispatchControlKind.ApplicationFocusGained or
        ScriptDispatchControlKind.ApplicationFocusLost => ScriptPacketWire.DispatchLifecycleEntrySize,
        ScriptDispatchControlKind.RetireReferences => ScriptPacketWire.RetirementIdentitySize,
        ScriptDispatchControlKind.Collision3D or
        ScriptDispatchControlKind.Collision2D => ScriptPacketWire.DispatchCollisionEntrySize,
        ScriptDispatchControlKind.Trigger3D or
        ScriptDispatchControlKind.Trigger2D => ScriptPacketWire.DispatchTriggerEntrySize,
        _ => 0,
    };

    private static void ValidateFlatControlEntries(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control,
        int entrySize)
    {
        ReadOnlySpan<byte> entries = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            entrySize,
            "dispatch control entries");
        int entryCount = checked((int)control.EntryCount);
        switch (control.Kind)
        {
            case ScriptDispatchControlKind.BindAttachment:
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptPacketWire.ReadDispatchAttachmentEntry(
                        entries[(index * ScriptPacketWire.DispatchAttachmentEntrySize)..]);
                }
                return;
            case ScriptDispatchControlKind.Awake:
            case ScriptDispatchControlKind.Enable:
            case ScriptDispatchControlKind.Disable:
            case ScriptDispatchControlKind.Destroy:
            case ScriptDispatchControlKind.ApplicationQuit:
            case ScriptDispatchControlKind.ApplicationFocusGained:
            case ScriptDispatchControlKind.ApplicationFocusLost:
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptPacketWire.ReadDispatchLifecycleEntry(
                        entries[(index * ScriptPacketWire.DispatchLifecycleEntrySize)..]);
                }
                return;
            case ScriptDispatchControlKind.Trigger3D:
            case ScriptDispatchControlKind.Trigger2D:
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptPacketWire.ReadDispatchTriggerEntry(
                        entries[(index * ScriptPacketWire.DispatchTriggerEntrySize)..]);
                }
                return;
            case ScriptDispatchControlKind.RetireReferences:
                var owners = new HashSet<(ulong, ulong, ulong, ulong)>();
                for (int index = 0; index < entryCount; index++)
                {
                    ScriptRetirementIdentityRecord retirement =
                        ScriptPacketWire.ReadRetirementIdentity(
                            entries[(index * ScriptPacketWire.RetirementIdentitySize)..]);
                    if (retirement.TableOwnerId == 0 || retirement.ReferenceId == 0 ||
                        retirement.ReferenceId > ReferenceAttachment.MaxReferenceId ||
                        retirement.TypeId == 0 || retirement.LayoutId == 0)
                    {
                        throw new InvalidDataException(
                            "Dispatch retirement entry contains an incomplete exact identity.");
                    }
                    if (!owners.Add((
                        retirement.TableOwnerId,
                        retirement.ReferenceId,
                        retirement.TypeId,
                        retirement.LayoutId)))
                    {
                        throw new InvalidDataException(
                            "Dispatch retirement entries contain a duplicate exact owner.");
                    }
                    try
                    {
                        ScriptReferenceHandleRegistry.ValidateRetirement(
                            retirement,
                            control.ContextEntityBits);
                    }
                    catch (ScriptDispatchFatalException)
                    {
                        throw;
                    }
                    catch (Exception error)
                    {
                        throw new ScriptDispatchFatalException(
                            "Managed retirement preflight violated exact ownership invariants.",
                            error);
                    }
                }
                return;
            default:
                throw new InvalidDataException(
                    "Nonempty dispatch control uses an unsupported entry schema.");
        }
    }

    private static int ValidateCollisionContacts(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control,
        int cursor,
        ref ulong aggregateContactCount)
    {
        int contactSize = control.Kind == ScriptDispatchControlKind.Collision3D
            ? ScriptPacketWire.DispatchContactPoint3DSize
            : ScriptPacketWire.DispatchContactPoint2DSize;
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchCollisionEntrySize,
            "dispatch collision entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchCollisionEntry entry = ScriptPacketWire.ReadDispatchCollisionEntry(
                entryBytes[(index * ScriptPacketWire.DispatchCollisionEntrySize)..]);
            aggregateContactCount = checked(aggregateContactCount + entry.ContactsCount);
            if (aggregateContactCount > ScriptPacketWire.MaxCollectionElements)
            {
                throw new InvalidDataException(
                    "Dispatch collision aggregate contact count exceeds the ABI limit.");
            }
            if (control.Kind == ScriptDispatchControlKind.Collision3D &&
                BitConverter.SingleToInt32Bits(entry.Impulse1) != 0)
            {
                throw new InvalidDataException("A 3D collision entry has a nonzero impulse1 lane.");
            }
            uint expectedOffset = entry.ContactsCount == 0 ? 0U : checked((uint)cursor);
            if (entry.ContactsOffset != expectedOffset)
                throw new InvalidDataException("Dispatch collision contacts are not canonically packed.");
            ReadOnlySpan<byte> contactBytes = ScriptPacketWire.SliceRecords(
                packet,
                entry.ContactsOffset,
                entry.ContactsCount,
                contactSize,
                "dispatch collision contacts");
            int contactCount = checked((int)entry.ContactsCount);
            for (int contactIndex = 0; contactIndex < contactCount; contactIndex++)
            {
                ReadOnlySpan<byte> contact = contactBytes[(contactIndex * contactSize)..];
                if (control.Kind == ScriptDispatchControlKind.Collision3D)
                    ScriptPacketWire.ReadDispatchContactPoint3D(contact);
                else
                    ScriptPacketWire.ReadDispatchContactPoint2D(contact);
            }
            cursor = ScriptPacketWire.Align8(checked(cursor + contactCount * contactSize));
        }
        return cursor;
    }
}
