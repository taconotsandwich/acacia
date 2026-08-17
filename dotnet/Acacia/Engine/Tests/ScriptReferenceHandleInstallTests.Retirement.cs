using Acacia.Engine;
using Acacia.Engine.Serialization;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptReferenceHandleInstallTests {

    [Fact]
    public void Installed_candidate_preserves_unrelated_owner_cache_and_registry_handle()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache source = SourceCache(0x904, exchange);
        ScriptOwnerCache other = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x905, 0x301, 0x401, 0x501),
            new ScriptPacketTransport(new RejectingExchange()));
        other.UpdateGraphRevision(1);

        IAcaciaReferenceObject? resolved = ScriptReferenceHandleRegistry.Resolve(
            source,
            Resolved(0x904, 4),
            (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference()));

        Assert.Same(candidate, resolved);
        other.UpdateGraphRevision(2);
        AssertCandidateHandleLive(exchange, candidate!);
        RetireRegisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Retirement_batch_validates_every_record_before_removing_any_registry_entry()
    {
        ScriptOwnerCache.EvictAll();
        RegisteredReference first = RegisterReference(0x906, 10);
        RegisteredReference second = RegisterReference(0x906, 11);
        ScriptRetirementIdentityRecord invalidSecond = second.Record with
        {
            GcHandle = first.Record.GcHandle,
        };

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.RetireBatch(
                [first.Record, invalidSecond],
                0x906));

        Assert.Same(first.Reference, first.Handle.Target);
        Assert.Same(second.Reference, second.Handle.Target);
        Assert.True(first.Reference.AcaciaReferenceAttachment.IsAttached);
        Assert.True(second.Reference.AcaciaReferenceAttachment.IsAttached);
        ScriptReferenceHandleRegistry.Retire(first.Record, 0x906);
        ScriptReferenceHandleRegistry.Retire(second.Record, 0x906);
    }

    [Fact]
    public void Retirement_batch_rejects_duplicate_owner_before_side_effects()
    {
        ScriptOwnerCache.EvictAll();
        RegisteredReference registered = RegisterReference(0x907, 12);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.RetireBatch(
                [registered.Record, registered.Record],
                0x907));

        Assert.Same(registered.Reference, registered.Handle.Target);
        Assert.True(registered.Reference.AcaciaReferenceAttachment.IsAttached);
        ScriptReferenceHandleRegistry.Retire(registered.Record, 0x907);
    }

    [Fact]
    public void Retirement_batch_retires_valid_records_in_owner_order()
    {
        ScriptOwnerCache.EvictAll();
        RegisteredReference first = RegisterReference(0x908, 13);
        RegisteredReference second = RegisterReference(0x908, 14);

        ScriptReferenceHandleRegistry.RetireBatch(
            [second.Record, first.Record],
            0x908);

        Assert.True(first.Reference.AcaciaReferenceAttachment.IsCollected);
        Assert.True(second.Reference.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void Retirement_batch_continues_after_invalidation_failure_and_frees_later_handles()
    {
        ScriptOwnerCache.EvictAll();
        RegisteredReference first = RegisterReference(0x90c, 18);
        RegisteredReference second = RegisterReference(0x90c, 19);
        first.Reference.ThrowOnInvalidate = true;

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.RetireBatch(
                [first.Record, second.Record],
                0x90c));

        Assert.True(first.Reference.AcaciaReferenceAttachment.IsAttached);
        Assert.True(second.Reference.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void Single_retirement_rejects_zero_identity_as_dispatch_fatal()
    {
        ScriptOwnerCache.EvictAll();

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Retire(default, 0x90d));
    }

    [Fact]
    public void Single_retirement_does_not_free_an_unproven_plain_object_handle()
    {
        ScriptOwnerCache.EvictAll();
        var target = new object();
        ManagedGCHandle handle = ManagedGCHandle.Alloc(target);
        try
        {
            ulong handleValue = unchecked(
                (ulong)ManagedGCHandle.ToIntPtr(handle).ToInt64());
            var retirement = new ScriptRetirementIdentityRecord(
                0x500,
                30,
                0x600,
                0x700,
                handleValue,
                ScriptRetirementReason.Reload);

            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptReferenceHandleRegistry.Retire(retirement, 0x90e));

            Assert.Same(target, handle.Target);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public void Single_retirement_does_not_free_a_foreign_owner_handle()
    {
        ScriptOwnerCache.EvictAll();
        var reference = new TestReference();
        reference.BindAcaciaReference(0x90f, 0x500, 31, 0x600, 0x700);
        ManagedGCHandle handle = ManagedGCHandle.Alloc(reference);
        try
        {
            ulong handleValue = unchecked(
                (ulong)ManagedGCHandle.ToIntPtr(handle).ToInt64());
            var retirement = new ScriptRetirementIdentityRecord(
                0x500,
                32,
                0x600,
                0x700,
                handleValue,
                ScriptRetirementReason.Reload);

            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptReferenceHandleRegistry.Retire(retirement, 0x90f));

            Assert.Same(reference, handle.Target);
            Assert.True(reference.AcaciaReferenceAttachment.IsAttached);
        }
        finally
        {
            ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
            if (attachment.IsAttached)
            {
                reference.InvalidateAcaciaReference(
                    attachment.EntityBits,
                    attachment.TableOwnerId,
                    attachment.ReferenceId,
                    attachment.TypeId,
                    attachment.LayoutId);
            }
            handle.Free();
        }
    }

    private static ScriptOwnerCache SourceCache(ulong entityBits, InstallExchange exchange)
    {
        ScriptOwnerCache cache = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(entityBits, 0x300, 0x400, 0x500),
            new ScriptPacketTransport(exchange));
        cache.UpdateGraphRevision(1);
        return cache;
    }

    private static ScriptResolvedReferenceValue Resolved(ulong entityBits, ulong referenceId)
    {
        _ = entityBits;
        return new ScriptResolvedReferenceValue(
            new ScriptResolvedReferenceRecord(
                1,
                7,
                0,
                ScriptResolvedReferenceRole.DynamicValue,
                ScriptResolvedReferenceFlags.NamePresent,
                referenceId,
                0x500,
                0x600,
                0x700,
                0,
                1,
                4),
            "Type");
    }

    private static void AssertCandidateHandleLive(
        InstallExchange exchange,
        TestReference candidate)
    {
        Assert.NotEqual(0UL, exchange.CandidateHandle);
        ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(
            new IntPtr(unchecked((long)exchange.CandidateHandle)));
        Assert.Same(candidate, handle.Target);
        Assert.True(candidate.AcaciaReferenceAttachment.IsAttached);
    }

    private static void FreeUnregisteredCandidate(
        InstallExchange exchange,
        TestReference candidate)
    {
        ScriptReferenceHandleRegistry.ReleaseQuarantinedForTests(exchange.CandidateHandle);
        Assert.True(candidate.AcaciaReferenceAttachment.IsCollected);
    }

    private static void RetireRegisteredCandidate(
        InstallExchange exchange,
        TestReference candidate)
    {
        ReferenceAttachment attachment = candidate.AcaciaReferenceAttachment;
        ScriptReferenceHandleRegistry.Retire(
            new ScriptRetirementIdentityRecord(
                attachment.TableOwnerId,
                attachment.ReferenceId,
                attachment.TypeId,
                attachment.LayoutId,
                exchange.CandidateHandle,
                ScriptRetirementReason.Reload),
            attachment.EntityBits);
    }

    private static RegisteredReference RegisterReference(
        ulong entityBits,
        ulong referenceId)
    {
        var reference = new TestReference();
        reference.BindAcaciaReference(
            entityBits,
            0x500,
            referenceId,
            reference.AcaciaReferenceTypeId,
            reference.AcaciaReferenceLayoutId);
        ManagedGCHandle handle = ManagedGCHandle.Alloc(reference);
        ulong handleValue = unchecked(
            (ulong)ManagedGCHandle.ToIntPtr(handle).ToInt64());
        var owner = new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            entityBits,
            reference.AcaciaReferenceTypeId,
            reference.AcaciaReferenceLayoutId,
            0x500,
            referenceId);
        ScriptReferenceHandleRegistry.RegisterCommitted(owner, reference, handle);
        return new RegisteredReference(
            reference,
            handle,
            new ScriptRetirementIdentityRecord(
                0x500,
                referenceId,
                reference.AcaciaReferenceTypeId,
                reference.AcaciaReferenceLayoutId,
                handleValue,
                ScriptRetirementReason.Reload));
    }

    private readonly record struct RegisteredReference(
        TestReference Reference,
        ManagedGCHandle Handle,
        ScriptRetirementIdentityRecord Record);

    private enum InstallMode
    {
        Throw,
        Rejected,
        InvalidUtf8Rejected,
        MalformedOk,
        TrailingOk,
        InvalidExistingWinner,
        Installed,
    }

    private sealed class InstallExchange : IScriptPacketExchange
    {
        private readonly ulong _winnerHandle;
        private readonly ulong _storageEpoch;

        internal InstallExchange(
            InstallMode mode,
            ulong winnerHandle = 0,
            ulong storageEpoch = 2)
        {
            Mode = mode;
            _winnerHandle = winnerHandle;
            _storageEpoch = storageEpoch;
        }

        internal InstallMode Mode { get; set; }

        internal ulong CandidateHandle { get; private set; }

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            ScriptInstallHandleRequestRecord install =
                ScriptPacketWire.ReadInstallHandleRequest(
                    packet.Slice(ScriptPacketWire.HeaderSize));
            CandidateHandle = install.CandidateHandle;
            if (Mode == InstallMode.Throw)
                throw new InvalidOperationException("injected install trap");
            if (Mode is InstallMode.Rejected or InstallMode.InvalidUtf8Rejected)
            {
                ReadOnlySpan<byte> detail = Mode == InstallMode.InvalidUtf8Rejected
                    ? new byte[] { 0xff }
                    : "rejected"u8;
                int errorUsedBytes = ScriptPacketWire.HeaderSize + detail.Length;
                packet[..errorUsedBytes].Clear();
                detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
                ScriptPacketWire.WriteHeader(
                    packet,
                    new ScriptPacketHeader(
                        request.Opcode,
                        ScriptPacketFlags.Response,
                        ScriptPacketStatus.HandleRejected,
                        checked((uint)errorUsedBytes),
                        checked((uint)errorUsedBytes),
                        0,
                        0,
                        ScriptPacketWire.HeaderSize,
                        checked((uint)detail.Length),
                        request.RequestId,
                        0,
                        0));
                return (uint)ScriptPacketStatus.HandleRejected;
            }

            int usedBytes = ScriptPacketWire.HeaderSize +
                ScriptPacketWire.InstallHandleResultSize +
                (Mode == InstallMode.TrailingOk ? 1 : 0);
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteInstallHandleResult(
                packet.Slice(ScriptPacketWire.HeaderSize),
                Mode == InstallMode.MalformedOk
                    ? new ScriptInstallHandleResultRecord(
                        0,
                        2,
                        ScriptInstallHandleResultFlags.InstalledCandidate)
                    : Mode == InstallMode.InvalidExistingWinner
                        ? new ScriptInstallHandleResultRecord(
                            _winnerHandle,
                            1,
                            ScriptInstallHandleResultFlags.ExistingWinner)
                        : new ScriptInstallHandleResultRecord(
                        CandidateHandle,
                        2,
                        ScriptInstallHandleResultFlags.InstalledCandidate));
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    ScriptPacketFlags.Response,
                    ScriptPacketStatus.Ok,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    1,
                    ScriptPacketWire.HeaderSize,
                    0,
                    0,
                    request.RequestId,
                    0,
                    _storageEpoch));
            return (uint)ScriptPacketStatus.Ok;
        }
    }

    private sealed class RejectingExchange : IScriptPacketExchange
    {
        public uint Exchange(Span<byte> packet)
            => throw new InvalidOperationException("No packet exchange was expected.");
    }

    private sealed class TestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        internal TestReference(ulong typeId = 0x600, ulong layoutId = 0x700)
        {
            AcaciaReferenceTypeId = typeId;
            AcaciaReferenceLayoutId = layoutId;
        }

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public ulong AcaciaReferenceTypeId { get; }

        public ulong AcaciaReferenceLayoutId { get; }

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => throw new NotSupportedException();

        public string AcaciaReferenceConcreteTypeName => "Type";

        public ulong AcaciaReferenceConcreteTypeId => 0x600;

        public ulong AcaciaReferenceExpectedLayoutId => 0x700;

        public ulong AcaciaReferenceLayoutHash => 0x700;

        internal bool ThrowOnInvalidate { get; set; }

        internal ulong BindReferenceIdOverride { get; set; }

        public ReadOnlyMemory<byte> AcaciaReferenceFixedBytes => ReadOnlyMemory<byte>.Empty;

        public IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>>
            AcaciaReferenceDynamicFields => Array.Empty<KeyValuePair<string, ReadOnlyMemory<byte>>>();

        public IReadOnlyList<ScriptReferenceCapturedDynamicField>
            AcaciaReferenceDynamicFieldRecords => Array.Empty<ScriptReferenceCapturedDynamicField>();

        public IReadOnlyList<IAcaciaReferenceObject?> AcaciaReferenceChildren =>
            Array.Empty<IAcaciaReferenceObject?>();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                BindReferenceIdOverride == 0 ? referenceId : BindReferenceIdOverride,
                typeId,
                layoutId);

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            if (ThrowOnInvalidate)
                throw new InvalidOperationException("injected reference invalidation failure");
            _attachment = _attachment.Invalidate(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }
    }
}
