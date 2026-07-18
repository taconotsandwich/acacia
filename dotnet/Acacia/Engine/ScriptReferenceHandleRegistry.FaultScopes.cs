using System.Runtime.InteropServices;
using System.Threading;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static partial class ScriptReferenceHandleRegistry
{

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
