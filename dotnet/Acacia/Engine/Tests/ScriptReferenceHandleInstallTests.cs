using Acacia.Engine;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptReferenceHandleInstallTests : IDisposable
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
