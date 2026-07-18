using System.Runtime.InteropServices;
using System.Threading;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static partial class ScriptReferenceHandleRegistry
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
}
