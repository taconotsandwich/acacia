using System.Buffers.Binary;
using System.Text;

namespace Acacia.Engine;

internal static partial class ScriptDispatchPacket
{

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
            case ScriptDispatchControlKind.InvokeMethod:
                return DispatchMethod(packet, control);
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
            case ScriptDispatchControlKind.InputProviders:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
                return InvokeManagedEntry(nameof(ScriptBridge.InvokeInputProviders), 0, InputProvidersCallback);
#else
                throw new InvalidDataException("Input provider dispatch is unavailable in this managed build.");
#endif
            case ScriptDispatchControlKind.InputFixedStep:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
                return InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeInputFixedStep),
                    0,
                    InputFixedStepCallback);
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
                ScriptDispatchControlKind.ApplicationQuit => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationQuit),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationQuitCallback),
                ScriptDispatchControlKind.ApplicationFocusGained => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationFocusGained),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationFocusGainedCallback),
                ScriptDispatchControlKind.ApplicationFocusLost => InvokeManagedEntry(
                    nameof(ScriptBridge.InvokeApplicationFocusLost),
                    entry.GcHandle,
                    new LifecycleInvocation(entry.GcHandle, entry.EntityBits),
                    ApplicationFocusLostCallback),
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
        float DeltaSeconds,
        ScriptFixedBlob FixedBlob);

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
