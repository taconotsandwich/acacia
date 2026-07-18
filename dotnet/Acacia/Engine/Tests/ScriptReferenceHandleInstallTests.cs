using Acacia.Engine;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptReferenceHandleInstallTests : IDisposable
{
    public void Dispose() => ScriptOwnerCache.EvictAll();

    [Fact]
    public void Transport_trap_retains_candidate_handle_and_is_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Throw);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x901, exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x991, 0x992, 0x993, 0x994),
            new ScriptPacketTransport(new RejectingExchange()));
        sibling.UpdateGraphRevision(1);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x901, 1),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
        Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
    }

    [Fact]
    public void Ambiguous_candidate_adopted_as_existing_then_retired_is_freed_once()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Throw);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x903, exchange);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x903, 3),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        ScriptResolvedReferenceValue existing = Resolved(0x903, 3);
        existing = existing with
        {
            Record = existing.Record with
            {
                Flags = ScriptResolvedReferenceFlags.HandlePresent |
                    ScriptResolvedReferenceFlags.NamePresent,
                GcHandle = exchange.CandidateHandle,
            },
        };
        IAcaciaReferenceObject? reconciled = ScriptReferenceHandleRegistry.Resolve(
            SourceCache(0x903, exchange),
            existing,
            (_, _) => throw new InvalidOperationException(
                "An existing quarantined handle must not invoke its factory."));

        Assert.Same(candidate, reconciled);
        RetireRegisteredCandidate(exchange, candidate!);
        Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
    }

    [Fact]
    public void Malformed_ok_result_retains_candidate_handle_and_is_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.MalformedOk);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x902, exchange);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x902, 2),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
        Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void Trailing_success_bytes_retain_candidate_handle_and_are_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.TrailingOk);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x90a, exchange);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x90a, 16),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        RetireRegisteredCandidate(exchange, candidate!);
        Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
    }

    [Fact]
    public void Existing_winner_reconciliation_failure_frees_rejected_candidate()
    {
        ScriptOwnerCache.EvictAll();
        ManagedGCHandle invalidWinner = ManagedGCHandle.Alloc(new object());
        try
        {
            ulong winnerValue = unchecked((ulong)ManagedGCHandle.ToIntPtr(invalidWinner).ToInt64());
            var exchange = new InstallExchange(InstallMode.InvalidExistingWinner, winnerValue);
            TestReference? candidate = null;
            ScriptOwnerCache cache = SourceCache(0x90b, exchange);

            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptReferenceHandleRegistry.Resolve(
                    cache,
                    Resolved(0x90b, 17),
                    (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

            Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
        }
        finally
        {
            invalidWinner.Free();
        }
    }

    [Fact]
    public void Cached_owner_rejects_zero_or_divergent_handles_from_a_new_scope()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache source = SourceCache(0x910, exchange);
        IAcaciaReferenceObject? installed = ScriptReferenceHandleRegistry.Resolve(
            source,
            Resolved(0x910, 23),
            (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference()));
        Assert.Same(candidate, installed);

        foreach (ulong incomingHandle in new[] { 0UL, exchange.CandidateHandle ^ 1UL })
        {
            ScriptOwnerCache newScope = SourceCache(0x910, exchange);
            ScriptResolvedReferenceValue resolved = Resolved(0x910, 23);
            resolved = resolved with
            {
                Record = resolved.Record with
                {
                    FieldId = 8,
                    WireOffset = 16,
                    GcHandle = incomingHandle,
                },
            };

            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptReferenceHandleRegistry.Resolve(
                    newScope,
                    resolved,
                    (_, _) => throw new InvalidOperationException(
                        "A cached owner must not invoke its factory.")));
            Assert.Throws<InvalidOperationException>(() => newScope.UpdateGraphRevision(2));
        }

        RetireRegisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Cached_owner_rejects_a_registry_handle_retargeted_to_another_object()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache source = SourceCache(0x911, exchange);
        _ = ScriptReferenceHandleRegistry.Resolve(
            source,
            Resolved(0x911, 24),
            (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference()));
        ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(
            new IntPtr(unchecked((long)exchange.CandidateHandle)));
        try
        {
            handle.Target = new object();
            ScriptOwnerCache newScope = SourceCache(0x911, exchange);
            ScriptResolvedReferenceValue resolved = Resolved(0x911, 24);
            resolved = resolved with
            {
                Record = resolved.Record with
                {
                    FieldId = 8,
                    WireOffset = 16,
                    GcHandle = exchange.CandidateHandle,
                },
            };

            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptReferenceHandleRegistry.Resolve(
                    newScope,
                    resolved,
                    (_, _) => throw new InvalidOperationException(
                        "A cached owner must not invoke its factory.")));
        }
        finally
        {
            handle.Target = candidate;
            RetireRegisteredCandidate(exchange, candidate!);
        }
    }

    [Fact]
    public void Wrong_intrinsic_factory_identity_stays_detached_without_allocating_handle()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        var wrong = new TestReference(typeId: 0x601, layoutId: 0x700);
        ScriptOwnerCache cache = SourceCache(0x90d, exchange);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x90d, 20),
                (_, _) => ReferenceFactoryResult.Created(wrong)));

        Assert.True(wrong.AcaciaReferenceAttachment.IsDetached);
        Assert.Equal(0UL, exchange.CandidateHandle);
    }

    [Fact]
    public void Mismatched_factory_binding_is_invalidated_by_its_observed_identity()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        var mismatched = new TestReference { BindReferenceIdOverride = 99 };
        ScriptOwnerCache cache = SourceCache(0x90d, exchange);

        Assert.Throws<InvalidDataException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x90d, 20),
                (_, _) => ReferenceFactoryResult.Created(mismatched)));

        Assert.True(mismatched.AcaciaReferenceAttachment.IsCollected);
        Assert.Equal(0UL, exchange.CandidateHandle);
    }

    [Fact]
    public void Pre_attached_factory_candidate_is_preserved_without_installing_a_handle()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Installed);
        var attached = new TestReference();
        attached.BindAcaciaReference(0x999, 0x998, 0x997, 0x600, 0x700);
        ScriptOwnerCache cache = SourceCache(0x90d, exchange);
        try
        {
            Assert.Throws<InvalidOperationException>(() =>
                ScriptReferenceHandleRegistry.Resolve(
                    cache,
                    Resolved(0x90d, 20),
                    (_, _) => ReferenceFactoryResult.Created(attached)));

            ReferenceAttachment attachment = attached.AcaciaReferenceAttachment;
            Assert.True(attachment.IsAttached);
            Assert.Equal(0x999UL, attachment.EntityBits);
            Assert.Equal(0UL, exchange.CandidateHandle);
        }
        finally
        {
            ReferenceAttachment attachment = attached.AcaciaReferenceAttachment;
            if (attachment.IsAttached)
            {
                attached.InvalidateAcaciaReference(
                    attachment.EntityBits,
                    attachment.TableOwnerId,
                    attachment.ReferenceId,
                    attachment.TypeId,
                    attachment.LayoutId);
            }
        }
    }

    [Fact]
    public void Installed_candidate_without_epoch_advance_is_fatal_and_retained()
    {
        ScriptOwnerCache.EvictAll();
        ScriptOwnerCache.ObserveStorageEpoch(2, reset: false);
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x90e, exchange);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x90e, 21),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        FreeUnregisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Installed_candidate_preserves_owner_caches_on_exact_epoch_advance()
    {
        ScriptOwnerCache.EvictAll();
        ScriptOwnerCache.ObserveStorageEpoch(1, reset: false);
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache source = SourceCache(0x912, exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x912, 0x301, 0x401, 0x501),
            new ScriptPacketTransport(new RejectingExchange()));
        sibling.UpdateGraphRevision(1);

        IAcaciaReferenceObject? installed = ScriptReferenceHandleRegistry.Resolve(
            source,
            Resolved(0x912, 25),
            (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference()));

        Assert.Same(candidate, installed);
        Assert.Equal(2UL, source.GraphRevision);
        Assert.Equal(2UL, sibling.GraphRevision);
        Assert.Equal(2UL, source.StorageEpoch);
        Assert.Equal(2UL, sibling.StorageEpoch);
        RetireRegisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Installed_candidate_with_intervening_epochs_keeps_handle_but_evicts_caches()
    {
        ScriptOwnerCache.EvictAll();
        ScriptOwnerCache.ObserveStorageEpoch(1, reset: false);
        var exchange = new InstallExchange(InstallMode.Installed, storageEpoch: 3);
        TestReference? candidate = null;
        ScriptOwnerCache source = SourceCache(0x913, exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x913, 0x301, 0x401, 0x501),
            new ScriptPacketTransport(new RejectingExchange()));
        sibling.UpdateGraphRevision(1);

        IAcaciaReferenceObject? installed = ScriptReferenceHandleRegistry.Resolve(
            source,
            Resolved(0x913, 26),
            (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference()));

        Assert.Same(candidate, installed);
        Assert.Throws<InvalidOperationException>(() => source.UpdateGraphRevision(3));
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(3));
        AssertCandidateHandleLive(exchange, candidate!);
        RetireRegisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Invalid_utf8_rejection_is_fatal_but_frees_candidate_and_evicts_caches()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.InvalidUtf8Rejected);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x90f, exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x997, 0x998, 0x999, 0x99a),
            new ScriptPacketTransport(new RejectingExchange()));
        sibling.UpdateGraphRevision(1);

        ScriptPacketException error = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x90f, 22),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        Assert.True(error.Fatal);
        Assert.True(candidate!.AcaciaReferenceAttachment.IsCollected);
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
    }

    [Fact]
    public void Definite_handle_rejection_frees_candidate_and_preserves_protocol_error()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new InstallExchange(InstallMode.Rejected);
        TestReference? rejected = null;
        ScriptOwnerCache cache = SourceCache(0x909, exchange);

        ScriptPacketException error = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x909, 15),
                (_, _) => ReferenceFactoryResult.Created(rejected = new TestReference())));

        Assert.Equal(ScriptPacketStatus.HandleRejected, error.Status);
        Assert.False(error.Fatal);
        Assert.True(rejected!.AcaciaReferenceAttachment.IsCollected);

        exchange.Mode = InstallMode.Installed;
        TestReference? installed = null;
        IAcaciaReferenceObject? resolved = ScriptReferenceHandleRegistry.Resolve(
            cache,
            Resolved(0x909, 15),
            (_, _) => ReferenceFactoryResult.Created(installed = new TestReference()));
        Assert.Same(installed, resolved);
        RetireRegisteredCandidate(exchange, installed!);
    }

    [Fact]
    public void Registry_failure_after_ok_retains_candidate_handle_and_is_fatal()
    {
        ScriptOwnerCache.EvictAll();
        ScriptOwnerCache.ObserveStorageEpoch(1, reset: false);
        var exchange = new InstallExchange(InstallMode.Installed);
        TestReference? candidate = null;
        ScriptOwnerCache cache = SourceCache(0x903, exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x903, 0x301, 0x401, 0x501),
            new ScriptPacketTransport(new RejectingExchange()));
        sibling.UpdateGraphRevision(1);
        using IDisposable fault = ScriptReferenceHandleRegistry.PushRegisterFaultForTests(
            () => throw new InvalidOperationException("injected install registry failure"));

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                cache,
                Resolved(0x903, 3),
                (_, _) => ReferenceFactoryResult.Created(candidate = new TestReference())));

        AssertCandidateHandleLive(exchange, candidate!);
        Assert.Throws<InvalidOperationException>(() => cache.UpdateGraphRevision(3));
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(3));
        FreeUnregisteredCandidate(exchange, candidate!);
    }

    [Fact]
    public void Committed_handle_registry_fault_is_collected_by_play_exit()
    {
        ScriptOwnerCache.EvictAll();
        var reference = new TestReference();
        reference.BindAcaciaReference(0x913, 0x500, 26, 0x600, 0x700);
        ManagedGCHandle handle = ManagedGCHandle.Alloc(reference);
        var owner = new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            0x913,
            reference.AcaciaReferenceTypeId,
            reference.AcaciaReferenceLayoutId,
            0x500,
            26);

        using (ScriptReferenceHandleRegistry.PushRegisterFaultForTests(
            () => throw new InvalidOperationException("injected commit registry failure")))
        {
            Assert.Throws<InvalidOperationException>(() =>
                ScriptReferenceHandleRegistry.RegisterCommitted(owner, reference, handle));
        }

        Assert.Same(reference, handle.Target);
        Assert.True(reference.AcaciaReferenceAttachment.IsAttached);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
        Assert.True(reference.AcaciaReferenceAttachment.IsCollected);
        ScriptReferenceHandleRegistry.ReleaseAllForPlayExit();
    }
}
