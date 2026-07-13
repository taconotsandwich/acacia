using System.Buffers.Binary;
using System.Text;

namespace Acacia.Engine;

internal static class ScriptDispatchPacket
{
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);
    [ThreadStatic]
    internal static Action? OverlayBeginForTests;
    [ThreadStatic]
    internal static Action? OverlayEndForTests;
    private static readonly Action SwapEventsCallback = ScriptBridge.InvokeSwapEvents;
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
            state.DeltaSeconds);
    private static readonly Action<PhaseInvocation> FixedUpdateCallback =
        static state => ScriptBridge.InvokeFixedUpdate(
            state.GcHandle,
            state.EntityBits,
            state.DeltaSeconds);
    private static readonly Action<PhaseInvocation> LateUpdateCallback =
        static state => ScriptBridge.InvokeLateUpdate(
            state.GcHandle,
            state.EntityBits,
            state.DeltaSeconds);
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

                Exception? fatal = header.Opcode switch
                {
                    ScriptPacketOpcode.DispatchPhase => DispatchPhase(packet, header),
                    ScriptPacketOpcode.DispatchControl => DispatchControls(packet, header),
                    _ => throw new InvalidDataException("Reverse managed dispatch only accepts phase or control packets."),
                };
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
        ScriptDispatchPhaseEntry[] entries = ScriptPacketWire.ReadDispatchPhaseEntries(packet, phase);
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
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds),
                            UpdateCallback),
                        ScriptDispatchPhase.FixedUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeFixedUpdate),
                            entry,
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds),
                            FixedUpdateCallback),
                        ScriptDispatchPhase.LateUpdate => InvokeEntry(
                            nameof(ScriptBridge.InvokeLateUpdate),
                            entry,
                            new PhaseInvocation(entry.GcHandle, entry.EntityBits, phase.DeltaSeconds),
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
    }

    private static int DispatchControlEntrySize(ScriptDispatchControlKind kind) => kind switch
    {
        ScriptDispatchControlKind.BindAttachment => ScriptPacketWire.DispatchAttachmentEntrySize,
        ScriptDispatchControlKind.Awake or
        ScriptDispatchControlKind.Enable or
        ScriptDispatchControlKind.Disable or
        ScriptDispatchControlKind.Destroy => ScriptPacketWire.DispatchLifecycleEntrySize,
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

    private static void ValidateNestedTail(
        ScriptPacketHeader header,
        int expectedOffset,
        int expectedLength,
        string operation)
    {
        if (header.PayloadOffset != checked((uint)expectedOffset) ||
            header.PayloadLength != checked((uint)expectedLength))
        {
            throw new InvalidDataException($"{operation} payload must cover the canonical whole nested tail.");
        }
    }

    private static Exception? DispatchControl(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        switch (control.Kind)
        {
            case ScriptDispatchControlKind.BeginFrame:
                ScriptBridge.InvokeBeginScriptFrame();
                return null;
            case ScriptDispatchControlKind.EndFrame:
                ScriptBridge.InvokeEndScriptFrame();
                return null;
            case ScriptDispatchControlKind.PumpEvents:
                return InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeSwapEvents),
                    0,
                    SwapEventsCallback);
            case ScriptDispatchControlKind.EntityDestroyed:
                ScriptBridge.InvokeEntityDestroyed(control.ContextEntityBits);
                return null;
            case ScriptDispatchControlKind.BindAttachment:
                return DispatchAttachments(packet, control);
            case ScriptDispatchControlKind.RetireReferences:
                DrainRetirements(packet, control);
                return null;
            case ScriptDispatchControlKind.Collision3D:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
                return DispatchCollision3D(packet, control);
#else
                throw new InvalidDataException("3D collision dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.Trigger3D:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
                return DispatchTrigger3D(packet, control);
#else
                throw new InvalidDataException("3D trigger dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.Collision2D:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
                return DispatchCollision2D(packet, control);
#else
                throw new InvalidDataException("2D collision dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.Trigger2D:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
                return DispatchTrigger2D(packet, control);
#else
                throw new InvalidDataException("2D trigger dispatch is unavailable in this managed build.");
#endif
        }

        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchLifecycleEntrySize,
            "dispatch lifecycle entries");
        int entryCount = checked((int)control.EntryCount);
        Exception? firstFatal = null;
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchLifecycleEntry entry = ScriptPacketWire.ReadDispatchLifecycleEntry(
                entryBytes[(index * ScriptPacketWire.DispatchLifecycleEntrySize)..]);
            Exception? fatal = control.Kind switch
            {
                ScriptDispatchControlKind.Awake => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeAwake),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    AwakeCallback),
                ScriptDispatchControlKind.Enable => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeEnable),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    EnableCallback),
                ScriptDispatchControlKind.Disable => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeDisable),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    DisableCallback),
                ScriptDispatchControlKind.Destroy => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeDestroy),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    DestroyCallback),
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

    private static Exception? DispatchAttachments(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchAttachmentEntrySize,
            "dispatch attachment entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchAttachmentEntry entry = ScriptPacketWire.ReadDispatchAttachmentEntry(
                entryBytes[(index * ScriptPacketWire.DispatchAttachmentEntrySize)..]);
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeBindAttachment),
                entry.GcHandle,
                new AttachmentInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.TypeId,
                    entry.AttachmentIdentity,
                    entry.Enabled),
                BindAttachmentCallback);
            if (fatal is not null)
                return fatal;
        }
        return null;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    private static Exception? DispatchCollision3D(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchCollisionEntrySize,
            "dispatch 3D collision entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchCollisionEntry entry = ScriptPacketWire.ReadDispatchCollisionEntry(
                entryBytes[(index * ScriptPacketWire.DispatchCollisionEntrySize)..]);
            ReadOnlySpan<byte> contactBytes = ScriptPacketWire.SliceRecords(
                packet,
                entry.ContactsOffset,
                entry.ContactsCount,
                ScriptPacketWire.DispatchContactPoint3DSize,
                "dispatch 3D contacts");
            var contacts = new ContactPoint3D[entry.ContactsCount];
            for (int contactIndex = 0; contactIndex < contacts.Length; contactIndex++)
            {
                ScriptDispatchContactPoint3D contact = ScriptPacketWire.ReadDispatchContactPoint3D(
                    contactBytes[(contactIndex * ScriptPacketWire.DispatchContactPoint3DSize)..]);
                contacts[contactIndex] = new ContactPoint3D(
                    new System.Numerics.Vector3(contact.PositionX, contact.PositionY, contact.PositionZ),
                    new System.Numerics.Vector3(contact.NormalX, contact.NormalY, contact.NormalZ),
                    contact.Penetration,
                    contact.Impulse);
            }
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeCollision3D),
                entry.GcHandle,
                new Collision3DInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.OtherEntityBits,
                    entry.Kind,
                    contacts,
                    entry.Impulse0),
                Collision3DCallback);
            if (fatal is not null)
                return fatal;
        }
        return null;
    }

    private static Exception? DispatchTrigger3D(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchTriggerEntrySize,
            "dispatch 3D trigger entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchTriggerEntry entry = ScriptPacketWire.ReadDispatchTriggerEntry(
                entryBytes[(index * ScriptPacketWire.DispatchTriggerEntrySize)..]);
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeTrigger3D),
                entry.GcHandle,
                new TriggerInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.OtherEntityBits,
                    entry.Kind),
                Trigger3DCallback);
            if (fatal is not null)
                return fatal;
        }
        return null;
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    private static Exception? DispatchCollision2D(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchCollisionEntrySize,
            "dispatch 2D collision entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchCollisionEntry entry = ScriptPacketWire.ReadDispatchCollisionEntry(
                entryBytes[(index * ScriptPacketWire.DispatchCollisionEntrySize)..]);
            ReadOnlySpan<byte> contactBytes = ScriptPacketWire.SliceRecords(
                packet,
                entry.ContactsOffset,
                entry.ContactsCount,
                ScriptPacketWire.DispatchContactPoint2DSize,
                "dispatch 2D contacts");
            var contacts = new ContactPoint2D[entry.ContactsCount];
            for (int contactIndex = 0; contactIndex < contacts.Length; contactIndex++)
            {
                ScriptDispatchContactPoint2D contact = ScriptPacketWire.ReadDispatchContactPoint2D(
                    contactBytes[(contactIndex * ScriptPacketWire.DispatchContactPoint2DSize)..]);
                contacts[contactIndex] = new ContactPoint2D(
                    new System.Numerics.Vector2(contact.PositionX, contact.PositionY),
                    new System.Numerics.Vector2(contact.NormalX, contact.NormalY),
                    contact.Penetration,
                    contact.Impulse);
            }
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeCollision2D),
                entry.GcHandle,
                new Collision2DInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.OtherEntityBits,
                    entry.Kind,
                    contacts,
                    entry.Impulse0,
                    entry.Impulse1),
                Collision2DCallback);
            if (fatal is not null)
                return fatal;
        }
        return null;
    }

    private static Exception? DispatchTrigger2D(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.DispatchTriggerEntrySize,
            "dispatch 2D trigger entries");
        int entryCount = checked((int)control.EntryCount);
        for (int index = 0; index < entryCount; index++)
        {
            ScriptDispatchTriggerEntry entry = ScriptPacketWire.ReadDispatchTriggerEntry(
                entryBytes[(index * ScriptPacketWire.DispatchTriggerEntrySize)..]);
            Exception? fatal = InvokeManagedEntry(
                nameof(ScriptBridge.InvokeTrigger2D),
                entry.GcHandle,
                new TriggerInvocation(
                    entry.GcHandle,
                    entry.EntityBits,
                    entry.OtherEntityBits,
                    entry.Kind),
                Trigger2DCallback);
            if (fatal is not null)
                return fatal;
        }
        return null;
    }
#endif

    private static void DrainRetirements(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control)
    {
        ReadOnlySpan<byte> entryBytes = ScriptPacketWire.SliceRecords(
            packet,
            control.EntriesOffset,
            control.EntryCount,
            ScriptPacketWire.RetirementIdentitySize,
            "dispatch retirement entries");
        int entryCount = checked((int)control.EntryCount);
        var identities = new ScriptRetirementIdentityRecord[entryCount];
        for (int index = 0; index < entryCount; index++)
        {
            identities[index] = ScriptPacketWire.ReadRetirementIdentity(
                entryBytes[(index * ScriptPacketWire.RetirementIdentitySize)..]);
        }
        ScriptReferenceHandleRegistry.RetireBatch(identities, control.ContextEntityBits);
    }

    private static Exception? InvokeEntry<TState>(
        string operation,
        ScriptDispatchPhaseEntry entry,
        TState state,
        Action<TState> callback) =>
        InvokeManagedEntry(operation, entry.GcHandle, state, callback);

    private static Exception? InvokeManagedEntry(
        string operation,
        ulong gcHandle,
        Action callback)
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
        Action<TState> callback)
    {
        BeginOverlayScope();
        return ScriptBridge.GuardForDispatchPacket(
            operation,
            gcHandle,
            state,
            callback);
    }

    private static uint WriteResponse(
        Span<byte> packet,
        DispatchIdentity identity,
        ScriptPacketStatus status,
        bool fatal,
        string? message)
    {
        packet.Clear();
        int detailLength = 0;
        if (status != ScriptPacketStatus.Ok)
        {
            string detail = string.IsNullOrEmpty(message) ? status.ToString() : message;
            int maximum = Math.Min(
                ScriptPacketWire.MaxUtf8Bytes,
                packet.Length - ScriptPacketWire.HeaderSize);
            detailLength = EncodeDetail(detail, packet[ScriptPacketWire.HeaderSize..], maximum);
            if (detailLength == 0)
                detailLength = EncodeDetail(status.ToString(), packet[ScriptPacketWire.HeaderSize..], maximum);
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
                identity.StorageEpoch));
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
                int bytes = StrictUtf8.GetByteCount(detail.AsSpan(0, characters));
                if (bytes <= maximum)
                    return StrictUtf8.GetBytes(detail.AsSpan(0, characters), destination);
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

    private readonly record struct LifecycleInvocation(
        ulong GcHandle,
        ulong EntityBits);

    private readonly record struct AttachmentInvocation(
        ulong GcHandle,
        ulong EntityBits,
        ulong TypeId,
        ulong AttachmentIdentity,
        byte Enabled);

    private readonly record struct PhaseInvocation(
        ulong GcHandle,
        ulong EntityBits,
        float DeltaSeconds);

    private readonly record struct TriggerInvocation(
        ulong GcHandle,
        ulong EntityBits,
        ulong OtherEntityBits,
        byte Kind);

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    private readonly record struct Collision3DInvocation(
        ulong GcHandle,
        ulong EntityBits,
        ulong OtherEntityBits,
        byte Kind,
        ContactPoint3D[] Contacts,
        float TotalImpulse);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    private readonly record struct Collision2DInvocation(
        ulong GcHandle,
        ulong EntityBits,
        ulong OtherEntityBits,
        byte Kind,
        ContactPoint2D[] Contacts,
        float TotalNormalImpulse,
        float TotalTangentImpulse);
#endif

    private readonly record struct DispatchIdentity(
        ScriptPacketOpcode Opcode,
        ulong RequestId,
        ulong StorageEpoch)
    {
        internal static DispatchIdentity ReadBestEffort(ReadOnlySpan<byte> packet)
        {
            ushort rawOpcode = BinaryPrimitives.ReadUInt16LittleEndian(packet[8..]);
            ScriptPacketOpcode opcode = rawOpcode == (ushort)ScriptPacketOpcode.DispatchPhase
                ? ScriptPacketOpcode.DispatchPhase
                : ScriptPacketOpcode.DispatchControl;
            ulong requestId = BinaryPrimitives.ReadUInt64LittleEndian(packet[40..]);
            ulong storageEpoch = BinaryPrimitives.ReadUInt64LittleEndian(packet[56..]);
            return new DispatchIdentity(
                opcode,
                requestId == 0 ? 1UL : requestId,
                storageEpoch == 0 ? 1UL : storageEpoch);
        }
    }
}
