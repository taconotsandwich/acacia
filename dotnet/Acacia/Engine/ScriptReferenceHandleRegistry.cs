using System.Runtime.InteropServices;
using System.Threading;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static class ScriptReferenceHandleRegistry
{
    private sealed class Entry
    {
        internal Entry(
            ScriptOwnerKey owner,
            IAcaciaReferenceObject reference,
            ManagedGCHandle handle,
            ulong handleValue)
        {
            Owner = owner;
            Reference = reference;
            Handle = handle;
            HandleValue = handleValue;
        }

        internal ScriptOwnerKey Owner { get; }

        internal IAcaciaReferenceObject Reference { get; }

        internal ManagedGCHandle Handle { get; }

        internal ulong HandleValue { get; }
    }

    private sealed class RetirementWork
    {
        internal RetirementWork(
            ScriptOwnerKey owner,
            ScriptRetirementIdentityRecord record)
        {
            Owner = owner;
            Record = record;
        }

        internal ScriptOwnerKey Owner { get; }

        internal ScriptRetirementIdentityRecord Record { get; }

        internal Entry? Entry { get; set; }

        internal bool IsQuarantined { get; set; }

        internal ManagedGCHandle? UntrackedHandle { get; set; }

        internal IAcaciaReferenceObject? UntrackedReference { get; set; }
    }

    private static readonly object Gate = new();
    private static readonly Dictionary<ScriptOwnerKey, Entry> Entries = new();
    private static readonly Dictionary<ulong, Entry> Quarantined = new();
    [ThreadStatic]
    private static Action? s_registerFault;
    private static long s_requestId;

    internal static IAcaciaReferenceObject? Resolve(
        ScriptOwnerCache sourceCache,
        ScriptResolvedReferenceValue resolved,
        Func<ulong, string, ReferenceFactoryResult> factory)
    {
        ArgumentNullException.ThrowIfNull(sourceCache);
        ArgumentNullException.ThrowIfNull(resolved);
        ArgumentNullException.ThrowIfNull(factory);
        ScriptResolvedReferenceRecord record = resolved.Record;
        if ((record.Flags & ScriptResolvedReferenceFlags.Null) != 0)
            return null;

        ScriptOwnerKey owner = ReferenceOwner(sourceCache.Owner.EntityBits, record);
        Entry? existing;
        lock (Gate)
            Entries.TryGetValue(owner, out existing);
        if (existing is not null)
        {
            try
            {
                if (record.GcHandle == 0 || record.GcHandle != existing.HandleValue)
                {
                    throw new InvalidDataException(
                        "A cached managed reference owner disagrees with its incoming native handle.");
                }
                if (!ReferenceEquals(existing.Handle.Target, existing.Reference))
                {
                    throw new InvalidDataException(
                        "A cached managed reference handle no longer targets its exact object.");
                }
                return RequireExactReference(existing.Reference, owner);
            }
            catch (Exception error)
            {
                ScriptOwnerCache.EvictAll();
                throw new ScriptDispatchFatalException(
                    "A cached managed reference handle violated its native OwnerKey.",
                    error);
            }
        }

        if (record.GcHandle != 0)
        {
            try
            {
                return RegisterExisting(owner, record.GcHandle);
            }
            catch (Exception error)
            {
                ScriptOwnerCache.EvictAll();
                throw new ScriptDispatchFatalException(
                    "A native resolved-reference handle could not be reconciled safely.",
                    error);
            }
        }
        if (resolved.CanonicalTypeName is not { Length: > 0 } canonicalTypeName)
            throw new InvalidDataException("A handle-less resolved reference has no canonical type name.");

        ReferenceFactoryResult created = factory(record.TypeId, canonicalTypeName);
        if (!created.Found)
        {
            ScriptReferenceRuntime.WarnMissingFactoryOnce(record.TypeId, canonicalTypeName);
            return null;
        }
        IAcaciaReferenceObject candidate = created.Reference
            ?? throw new InvalidOperationException("Reference factory returned no object.");
        if (candidate.AcaciaReferenceTypeId != owner.TypeId ||
            candidate.AcaciaReferenceLayoutId != owner.LayoutId)
        {
            throw new InvalidOperationException(
                "Reference factory returned an object with the wrong intrinsic type or layout identity.");
        }
        if (!candidate.AcaciaReferenceAttachment.IsDetached)
        {
            throw new InvalidOperationException(
                "Reference factory returned an object that was not detached.");
        }
        try
        {
            candidate.BindAcaciaReference(
                owner.EntityBits,
                owner.TableOwnerId,
                owner.ReferenceId,
                owner.TypeId,
                owner.LayoutId);
            RequireExactReference(candidate, owner);
        }
        catch (Exception bindFailure)
        {
            try
            {
                if (candidate.AcaciaReferenceAttachment.IsAttached)
                    InvalidateObservedAttachment(candidate);
            }
            catch (Exception cleanupFailure)
            {
                throw new AggregateException(bindFailure, cleanupFailure);
            }
            throw;
        }

        ManagedGCHandle candidateHandle = ManagedGCHandle.Alloc(candidate, GCHandleType.Normal);
        ulong candidateValue = HandleValue(candidateHandle);
        if (candidateValue == 0)
        {
            candidateHandle.Free();
            Invalidate(candidate, owner);
            throw new InvalidOperationException("Managed reference handle allocation returned zero.");
        }

        bool retained = false;
        bool registered = false;
        try
        {
            var install = new ScriptInstallHandleRequestRecord(
                owner,
                sourceCache.GraphRevision,
                candidateValue);
            ScriptPacketRequest request = ScriptPacketRequests.InstallHandles(
                [install],
                NextRequestId());
            ScriptPacketResponse response;
            try
            {
                response = sourceCache.Transport.Send(request);
            }
            catch (Exception error)
            {
                retained = true;
                ScriptOwnerCache.EvictAll();
                throw new ScriptDispatchFatalException(
                    "Script reference handle installation has an ambiguous native outcome.",
                    error);
            }

            using (response)
            {
                if (response.Header.Status != ScriptPacketStatus.Ok)
                {
                    try
                    {
                        response.ThrowIfFailed("Script reference handle installation");
                    }
                    catch (ScriptPacketException error)
                    {
                        if (error.Fatal)
                            ScriptOwnerCache.EvictAll();
                        throw;
                    }
                }

                retained = true;
                try
                {
                    ReadOnlySpan<byte> records = response.TopRecords(
                        ScriptPacketWire.InstallHandleResultSize);
                    if (response.Header.RecordCount != 1 ||
                        response.Header.RecordsOffset != ScriptPacketWire.HeaderSize ||
                        response.Header.UsedBytes != ScriptPacketWire.HeaderSize +
                            ScriptPacketWire.InstallHandleResultSize ||
                        response.Header.PayloadOffset != 0 || response.Header.PayloadLength != 0)
                    {
                        throw new InvalidDataException(
                            "Handle-install response must contain exactly one canonical result.");
                    }
                    ScriptInstallHandleResultRecord result =
                        ScriptPacketWire.ReadInstallHandleResult(records);
                    if (result.WinnerHandle == 0 || result.GraphRevision == 0)
                    {
                        throw new InvalidDataException(
                            "Handle-install response contains a reserved zero result.");
                    }
                    bool installedCandidate =
                        (result.Flags & ScriptInstallHandleResultFlags.InstalledCandidate) != 0;
                    bool existingWinner =
                        (result.Flags & ScriptInstallHandleResultFlags.ExistingWinner) != 0;
                    if (installedCandidate == existingWinner ||
                        installedCandidate != (result.WinnerHandle == candidateValue))
                    {
                        throw new InvalidDataException(
                            "Handle-install response flags disagree with the winner.");
                    }
                    retained = installedCandidate;
                    ulong expectedGraphRevision = install.ExpectedGraphRevision;
                    if (installedCandidate)
                    {
                        if (expectedGraphRevision == ulong.MaxValue ||
                            result.GraphRevision != expectedGraphRevision + 1)
                        {
                            throw new InvalidDataException(
                                "Installed handle result did not advance graph revision exactly once.");
                        }
                    }
                    else if (result.GraphRevision != expectedGraphRevision)
                    {
                        throw new InvalidDataException(
                            "Existing handle winner changed graph revision.");
                    }

                    bool resetCaches =
                        (response.Header.Flags & ScriptPacketFlags.ResetCaches) != 0;
                    if (installedCandidate && !resetCaches)
                    {
                        ScriptOwnerCache.ObserveReferenceHandleInstallation(
                            sourceCache,
                            response.Header.StorageEpoch,
                            expectedGraphRevision,
                            result.GraphRevision);
                    }
                    else
                    {
                        sourceCache.UpdateGraphRevision(result.GraphRevision);
                        ScriptOwnerCache.ObserveStorageEpoch(
                            response.Header.StorageEpoch,
                            reset: installedCandidate || resetCaches,
                            requireAdvance: installedCandidate);
                    }
                    if (installedCandidate)
                    {
                        s_registerFault?.Invoke();
                        lock (Gate)
                        {
                            if (!Entries.TryAdd(
                                    owner,
                                    new Entry(owner, candidate, candidateHandle, candidateValue)))
                            {
                                throw new InvalidOperationException(
                                    "Installed reference handle collided in the managed registry.");
                            }
                            registered = true;
                        }
                        return candidate;
                    }

                    IAcaciaReferenceObject winner =
                        RegisterExisting(owner, result.WinnerHandle);
                    Invalidate(candidate, owner);
                    retained = false;
                    return winner;
                }
                catch (Exception error)
                {
                    ScriptOwnerCache.EvictAll();
                    throw new ScriptDispatchFatalException(
                        "Script reference handle installation could not reconcile a successful native result.",
                        error);
                }
            }
        }
        finally
        {
            if (retained && !registered)
            {
                Quarantine(owner, candidate, candidateHandle, candidateValue);
            }
            else if (!retained)
            {
                try
                {
                    if (candidate.AcaciaReferenceAttachment.IsAttached)
                        Invalidate(candidate, owner);
                }
                finally
                {
                    candidateHandle.Free();
                }
            }
        }
    }

    internal static void RegisterCommitted(
        ScriptOwnerKey owner,
        IAcaciaReferenceObject reference,
        ManagedGCHandle handle)
        => RegisterCommitted(owner, reference, handle, HandleValue(handle));

    internal static void RegisterCommitted(
        ScriptOwnerKey owner,
        IAcaciaReferenceObject reference,
        ManagedGCHandle handle,
        ulong handleValue)
    {
        ArgumentNullException.ThrowIfNull(reference);
        Quarantine(owner, reference, handle, handleValue);
        owner.Validate();
        if (owner.Kind != ScriptOwnerKind.Reference)
            throw new ArgumentException("Only reference owners have managed reference handles.", nameof(owner));
        RequireExactReference(reference, owner);
        if (HandleValue(handle) != handleValue)
            throw new InvalidOperationException("Committed reference handle value changed before registration.");
        s_registerFault?.Invoke();
        lock (Gate)
        {
            if (Entries.ContainsKey(owner))
                throw new InvalidOperationException("Committed reference handle is already registered.");
            Entry quarantined = FindQuarantined(owner, reference, handleValue)
                ?? throw new InvalidOperationException("Committed reference handle lost its quarantine.");
            Entries.Add(owner, quarantined);
            CommitQuarantineAdoption(owner, handleValue, quarantined);
        }
    }

    internal static void QuarantineNativeOwned(
        ScriptOwnerKey owner,
        IAcaciaReferenceObject reference,
        ManagedGCHandle handle,
        ulong handleValue)
    {
        ArgumentNullException.ThrowIfNull(reference);
        Quarantine(owner, reference, handle, handleValue);
    }

    internal static IDisposable PushRegisterFaultForTests(Action fault)
    {
        ArgumentNullException.ThrowIfNull(fault);
        Action? previous = s_registerFault;
        s_registerFault = fault;
        return new RegisterFaultScope(previous);
    }

    internal static void ValidateRetirement(
        ScriptRetirementIdentityRecord retired,
        ulong entityBits)
    {
        ScriptOwnerKey owner = RetirementOwner(retired, entityBits);
        owner.Validate();
        Entry? entry;
        lock (Gate)
            Entries.TryGetValue(owner, out entry);
        if (entry is not null)
        {
            if (retired.GcHandle == 0 || retired.GcHandle != entry.HandleValue)
            {
                throw new InvalidDataException(
                    "Retirement handle does not match the exact managed registry entry.");
            }
            RequireExactReference(entry.Reference, owner);
            if (!ReferenceEquals(entry.Handle.Target, entry.Reference))
            {
                throw new InvalidDataException(
                    "Retirement registry handle no longer targets its exact reference object.");
            }
            return;
        }
        if (retired.GcHandle == 0)
            return;
        try
        {
            ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(HandlePointer(retired.GcHandle));
            if (handle.Target is not IAcaciaReferenceObject reference)
            {
                throw new InvalidDataException(
                    "Retirement handle does not target a managed reference object.");
            }
            RequireExactReference(reference, owner);
        }
        catch (InvalidDataException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new InvalidDataException(
                "Retirement handle could not be validated against its exact owner identity.",
                error);
        }
    }

    internal static void RetireBatch(
        ReadOnlySpan<ScriptRetirementIdentityRecord> retirements,
        ulong entityBits)
    {
        if (retirements.IsEmpty)
            return;
        try
        {
            var work = new RetirementWork[retirements.Length];
            for (int index = 0; index < retirements.Length; index++)
            {
                ScriptRetirementIdentityRecord record = retirements[index];
                ScriptOwnerKey owner = RetirementOwner(record, entityBits);
                owner.Validate();
                work[index] = new RetirementWork(owner, record);
            }
            Array.Sort(work, static (left, right) => left.Owner.CompareTo(right.Owner));
            for (int index = 1; index < work.Length; index++)
            {
                if (work[index - 1].Owner == work[index].Owner)
                {
                    throw new InvalidDataException(
                        "Retirement batch contains a duplicate reference owner identity.");
                }
            }

            lock (Gate)
            {
                foreach (RetirementWork item in work)
                {
                    if (Entries.TryGetValue(item.Owner, out Entry? entry))
                    {
                        ValidateTrackedRetirement(item.Record, item.Owner, entry);
                        item.Entry = entry;
                    }
                    else if (Quarantined.TryGetValue(item.Record.GcHandle, out Entry? quarantined))
                    {
                        ValidateTrackedRetirement(item.Record, item.Owner, quarantined);
                        item.Entry = quarantined;
                        item.IsQuarantined = true;
                    }
                    else if (item.Record.GcHandle != 0)
                    {
                        ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(
                            HandlePointer(item.Record.GcHandle));
                        if (handle.Target is not IAcaciaReferenceObject reference)
                        {
                            throw new InvalidDataException(
                                "Retirement handle does not target a managed reference object.");
                        }
                        RequireExactReference(reference, item.Owner);
                        item.UntrackedHandle = handle;
                        item.UntrackedReference = reference;
                    }
                }

                foreach (RetirementWork item in work)
                {
                    if (item.Entry is null)
                        continue;
                    bool removed;
                    if (item.IsQuarantined)
                    {
                        removed = Quarantined.Remove(
                            item.Record.GcHandle,
                            out Entry? removedEntry) &&
                            ReferenceEquals(removedEntry, item.Entry);
                    }
                    else
                    {
                        removed = Entries.Remove(item.Owner, out Entry? removedEntry) &&
                            ReferenceEquals(removedEntry, item.Entry);
                    }
                    if (!removed)
                    {
                        throw new InvalidOperationException(
                            "Validated retirement registry state changed before removal.");
                    }
                }
            }

            var cleanupFailures = new List<Exception>();
            foreach (RetirementWork item in work)
            {
                try
                {
                    ScriptOwnerCache.Evict(item.Owner);
                    if (item.Entry is Entry entry)
                    {
                        InvalidateAndFree(entry.Reference, item.Owner, entry.Handle);
                    }
                    else if (item.UntrackedHandle is ManagedGCHandle untracked)
                    {
                        InvalidateAndFree(
                            item.UntrackedReference!,
                            item.Owner,
                            untracked);
                    }
                }
                catch (Exception error)
                {
                    cleanupFailures.Add(error);
                }
            }
            if (cleanupFailures.Count != 0)
                throw new AggregateException(cleanupFailures);
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                "Managed reference retirement batch violated exact ownership invariants.",
                error);
        }
    }

    internal static void Retire(ScriptRetirementIdentityRecord retired, ulong entityBits)
        => RetireBatch([retired], entityBits);

    internal static void ReleaseAllForPlayExit()
    {
        Entry[] entries;
        lock (Gate)
        {
            entries = Entries.Values
                .Concat(Quarantined.Values)
                .DistinctBy(static entry => entry.HandleValue)
                .ToArray();
            Entries.Clear();
            Quarantined.Clear();
        }

        var failures = new List<Exception>();
        var retained = new List<Entry>();
        foreach (Entry entry in entries)
        {
            bool handleFreed = false;
            try
            {
                InvalidateAndFree(
                    entry.Reference,
                    entry.Owner,
                    entry.Handle,
                    out handleFreed);
            }
            catch (Exception error)
            {
                failures.Add(error);
                if (!handleFreed)
                    retained.Add(entry);
            }
        }
        if (retained.Count != 0)
        {
            lock (Gate)
            {
                foreach (Entry entry in retained)
                    Quarantined.TryAdd(entry.HandleValue, entry);
            }
        }
        ScriptOwnerCache.EvictAll();
        if (failures.Count != 0)
            throw new AggregateException(failures);
    }

    internal static void ReleaseAllForAdministrativeExit()
    {
        Entry[] entries;
        lock (Gate)
        {
            entries = Entries.Values
                .Concat(Quarantined.Values)
                .DistinctBy(static entry => entry.HandleValue)
                .ToArray();
            Entries.Clear();
            Quarantined.Clear();
        }

        var failures = new List<Exception>();
        var retained = new List<Entry>();
        foreach (Entry entry in entries)
        {
            try
            {
                entry.Handle.Free();
            }
            catch (Exception error)
            {
                failures.Add(error);
                retained.Add(entry);
            }
        }
        if (retained.Count != 0)
        {
            lock (Gate)
            {
                foreach (Entry entry in retained)
                    Quarantined.TryAdd(entry.HandleValue, entry);
            }
        }
        ScriptOwnerCache.EvictAll();
        if (failures.Count != 0)
            throw new AggregateException(failures);
    }

    internal static void ReleaseQuarantinedForTests(ulong handleValue)
    {
        Entry? entry;
        lock (Gate)
            Quarantined.Remove(handleValue, out entry);
        if (entry is not null)
            InvalidateAndFree(entry.Reference, entry.Owner, entry.Handle);
    }

    internal static int TrackedHandleCountForTests
    {
        get
        {
            lock (Gate)
                return Entries.Values
                    .Concat(Quarantined.Values)
                    .DistinctBy(static entry => entry.HandleValue)
                    .Count();
        }
    }

    private static void Quarantine(
        ScriptOwnerKey owner,
        IAcaciaReferenceObject reference,
        ManagedGCHandle handle,
        ulong handleValue)
    {
        lock (Gate)
        {
            if (Quarantined.TryGetValue(handleValue, out Entry? existing))
            {
                if (existing.Owner != owner || !ReferenceEquals(existing.Reference, reference))
                {
                    throw new InvalidOperationException(
                        "Quarantined reference handle collided with a different owner.");
                }
                return;
            }
            Quarantined.Add(
                handleValue,
                new Entry(owner, reference, handle, handleValue));
        }
    }

    private static void ValidateTrackedRetirement(
        ScriptRetirementIdentityRecord retired,
        ScriptOwnerKey owner,
        Entry entry)
    {
        if (retired.GcHandle == 0 || retired.GcHandle != entry.HandleValue)
        {
            throw new InvalidDataException(
                "Retirement handle does not match the exact managed registry entry.");
        }
        RequireExactReference(entry.Reference, owner);
        if (!ReferenceEquals(entry.Handle.Target, entry.Reference))
        {
            throw new InvalidDataException(
                "Retirement registry handle no longer targets its exact reference object.");
        }
    }

    private static IAcaciaReferenceObject RegisterExisting(
        ScriptOwnerKey owner,
        ulong handleValue)
    {
        if (handleValue == 0)
            throw new InvalidDataException("Resolved reference uses reserved handle zero.");
        ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(HandlePointer(handleValue));
        if (handle.Target is not IAcaciaReferenceObject reference)
            throw new InvalidDataException("Resolved reference handle does not target a reference object.");
        RequireExactReference(reference, owner);
        lock (Gate)
        {
            if (Entries.TryGetValue(owner, out Entry? existing))
            {
                if (existing.HandleValue != handleValue || !ReferenceEquals(existing.Reference, reference))
                    throw new InvalidDataException("Resolved reference identity has a colliding managed handle.");
                return existing.Reference;
            }
            Entry? quarantined = FindQuarantined(owner, reference, handleValue);
            Entry entry = quarantined ?? new Entry(owner, reference, handle, handleValue);
            Entries.Add(owner, entry);
            if (quarantined is not null)
                CommitQuarantineAdoption(owner, handleValue, quarantined);
        }
        return reference;
    }

    private static Entry? FindQuarantined(
        ScriptOwnerKey owner,
        IAcaciaReferenceObject reference,
        ulong handleValue)
    {
        if (!Quarantined.TryGetValue(handleValue, out Entry? quarantined))
            return null;
        if (quarantined.Owner != owner || !ReferenceEquals(quarantined.Reference, reference))
        {
            throw new InvalidDataException(
                "Quarantined reference handle disagrees with its reconciled owner.");
        }
        return quarantined;
    }

    private static void CommitQuarantineAdoption(
        ScriptOwnerKey owner,
        ulong handleValue,
        Entry expected)
    {
        if (Quarantined.Remove(handleValue, out Entry? removed) &&
            ReferenceEquals(removed, expected))
        {
            return;
        }
        Entries.Remove(owner);
        throw new InvalidOperationException(
            "Quarantined reference handle changed during registry adoption.");
    }

    private static void InvalidateAndFree(
        IAcaciaReferenceObject reference,
        ScriptOwnerKey owner,
        ManagedGCHandle handle)
    {
        InvalidateAndFree(reference, owner, handle, out _);
    }

    private static void InvalidateAndFree(
        IAcaciaReferenceObject reference,
        ScriptOwnerKey owner,
        ManagedGCHandle handle,
        out bool handleFreed)
    {
        handleFreed = false;
        Exception? invalidationFailure = null;
        try
        {
            if (reference.AcaciaReferenceAttachment.IsAttached)
            {
                RequireExactReference(reference, owner);
                Invalidate(reference, owner);
            }
        }
        catch (Exception error)
        {
            invalidationFailure = error;
        }

        try
        {
            handle.Free();
            handleFreed = true;
        }
        catch (Exception freeFailure)
        {
            if (invalidationFailure is not null)
                throw new AggregateException(invalidationFailure, freeFailure);
            throw;
        }
        if (invalidationFailure is not null)
            throw invalidationFailure;
    }

    private static IAcaciaReferenceObject RequireExactReference(
        IAcaciaReferenceObject reference,
        ScriptOwnerKey owner)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        if (!attachment.IsAttached ||
            reference.AcaciaReferenceTypeId != owner.TypeId ||
            reference.AcaciaReferenceLayoutId != owner.LayoutId ||
            attachment.EntityBits != owner.EntityBits ||
            attachment.TableOwnerId != owner.TableOwnerId ||
            attachment.ReferenceId != owner.ReferenceId ||
            attachment.TypeId != owner.TypeId ||
            attachment.LayoutId != owner.LayoutId)
        {
            throw new InvalidDataException("Managed reference object does not exactly match its OwnerKey.");
        }
        return reference;
    }

    private static void Invalidate(IAcaciaReferenceObject reference, ScriptOwnerKey owner)
        => reference.InvalidateAcaciaReference(
            owner.EntityBits,
            owner.TableOwnerId,
            owner.ReferenceId,
            owner.TypeId,
            owner.LayoutId);

    private static void InvalidateObservedAttachment(IAcaciaReferenceObject reference)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        reference.InvalidateAcaciaReference(
            attachment.EntityBits,
            attachment.TableOwnerId,
            attachment.ReferenceId,
            attachment.TypeId,
            attachment.LayoutId);
    }

    private static ScriptOwnerKey ReferenceOwner(
        ulong entityBits,
        ScriptResolvedReferenceRecord record)
        => new(
            ScriptOwnerKind.Reference,
            entityBits,
            record.TypeId,
            record.LayoutId,
            record.TableOwnerId,
            record.ReferenceId);

    private static ScriptOwnerKey RetirementOwner(
        ScriptRetirementIdentityRecord record,
        ulong entityBits)
        => new(
            ScriptOwnerKind.Reference,
            entityBits,
            record.TypeId,
            record.LayoutId,
            record.TableOwnerId,
            record.ReferenceId);

    private static ulong HandleValue(ManagedGCHandle handle)
    {
        long value = ManagedGCHandle.ToIntPtr(handle).ToInt64();
        return unchecked((ulong)value);
    }

    private static IntPtr HandlePointer(ulong value)
        => IntPtr.Size == sizeof(long)
            ? new IntPtr(unchecked((long)value))
            : new IntPtr(checked((int)value));

    private static ulong NextRequestId()
    {
        ulong value = unchecked((ulong)Interlocked.Increment(ref s_requestId));
        return value == 0
            ? unchecked((ulong)Interlocked.Increment(ref s_requestId))
            : value;
    }

    private sealed class RegisterFaultScope : IDisposable
    {
        private Action? _previous;

        internal RegisterFaultScope(Action? previous)
        {
            _previous = previous;
        }

        public void Dispose()
        {
            s_registerFault = _previous;
            _previous = null;
        }
    }
}
