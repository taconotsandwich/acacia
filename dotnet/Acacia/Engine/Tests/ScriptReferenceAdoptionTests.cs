using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Runtime.CompilerServices;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptReferenceAdoptionTests : IDisposable
{
    private const ulong EntityBits = 0x0000_0002_0000_0001;
    private const ulong ScriptTypeId = 0x1111_2222_3333_4444;
    private const ulong TableOwnerId = 73;
    private const ulong TypeId = 0xA123_4567_89AB_CDEF;
    private const ulong LayoutId = 91;

    public ScriptReferenceAdoptionTests()
    {
        ScriptThread.MarkCurrent();
        ScriptReferenceRuntime.ResetForTests();
    }

    public void Dispose()
    {
        ScriptReferenceRuntime.ResetForTests();
    }

    [Fact]
    public void DetachedGraphAdoption_BindsCyclesInstallsHandlesAndClearsScratch()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var second = new AdoptReference(TypeId + 1);
        first.Child = second;
        second.Child = first;

        ScriptReferenceRuntime.WriteScriptReferenceField(
            CreateScript(),
            "Root",
            expectedPreviousReferenceId: 0,
            first);

        Assert.True(first.AcaciaReferenceAttachment.IsAttached);
        Assert.True(second.AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(TableOwnerId, first.AcaciaReferenceAttachment.TableOwnerId);
        Assert.Equal(100UL, first.AcaciaReferenceAttachment.ReferenceId);
        Assert.Equal(101UL, second.AcaciaReferenceAttachment.ReferenceId);
        Assert.Equal(1, first.ClearCalls);
        Assert.Equal(1, second.ClearCalls);
        Assert.Null(first.Child);
        Assert.Null(second.Child);
        Assert.Equal(2, native.InstallCalls);
        Assert.Equal(1, native.CollectCalls);
        Assert.Equal(0, native.RollbackCalls);
        Assert.Equal(2UL, ReadRid(native.LastMutation!.Nodes[0].FixedBlob));
        Assert.Equal(1UL, ReadRid(native.LastMutation.Nodes[1].FixedBlob));
    }

    [Fact]
    public void DetachedGraphAdoption_RollsBackExactBindingsWhenBindVerificationFails()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var broken = new NoBindReference(TypeId + 1);
        first.Child = broken;

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                first));

        Assert.True(first.AcaciaReferenceAttachment.IsCollected);
        Assert.True(broken.AcaciaReferenceAttachment.IsDetached);
        Assert.Equal(1, native.RollbackCalls);
        Assert.Equal(0, native.InstallCalls);
    }

    [Fact]
    public void DetachedGraphAdoption_RollsBackAndDrainsInstalledHandlesOnLaterFailure()
    {
        using var native = new AdoptionNativeBridge { FailInstallCall = 2 };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var second = new AdoptReference(TypeId + 1);
        first.Child = second;

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                first));

        Assert.True(first.AcaciaReferenceAttachment.IsCollected);
        Assert.True(second.AcaciaReferenceAttachment.IsCollected);
        Assert.Equal(1, native.RollbackCalls);
        Assert.Empty(native.InstalledHandles);
    }

    [Fact]
    public void DetachedGraphAdoption_RollsBackWhenGeneratedScratchClearThrows()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var second = new AdoptReference(TypeId + 1) { ThrowOnClear = true };
        first.Child = second;

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                first));

        Assert.True(first.AcaciaReferenceAttachment.IsCollected);
        Assert.True(second.AcaciaReferenceAttachment.IsCollected);
        Assert.Equal(1, native.RollbackCalls);
        Assert.Empty(native.InstalledHandles);
    }

    [Fact]
    public void DetachedGraphAdoption_DoesNotDoubleFreeHandlesWhenRollbackDrainReportsAnError()
    {
        using var native = new AdoptionNativeBridge
        {
            CorruptRollbackConcreteTypeIndex = 0,
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var second = new AdoptReference(TypeId + 1) { ThrowOnClear = true };
        first.Child = second;

        AggregateException error = Assert.Throws<AggregateException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                first));

        Assert.Equal(2, error.InnerExceptions.Count);
        Assert.True(first.AcaciaReferenceAttachment.IsCollected);
        Assert.True(second.AcaciaReferenceAttachment.IsCollected);
        Assert.Equal(1, native.RollbackCalls);
        Assert.Empty(native.InstalledHandles);
    }

    [Fact]
    public void DetachedGraphAdoption_RollsBackMalformedNativeIdentityBeforeBinding()
    {
        using var native = new AdoptionNativeBridge { WrongConcreteTypeIndex = 1 };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var first = new AdoptReference(TypeId);
        var second = new AdoptReference(TypeId + 1);
        first.Child = second;

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                first));

        Assert.True(first.AcaciaReferenceAttachment.IsDetached);
        Assert.True(second.AcaciaReferenceAttachment.IsDetached);
        Assert.Equal(1, native.RollbackCalls);
        Assert.Equal(0, native.InstallCalls);
    }

    [Fact]
    public void DirectAssignment_CollectsInvalidatesAndFreesDisconnectedShells()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var old = new AdoptReference(TypeId);
        old.BindAcaciaReference(EntityBits, TableOwnerId, 77, TypeId, LayoutId);
        ManagedGCHandle oldHandle = ManagedGCHandle.Alloc(old);
        ulong oldHandleValue = HandleValue(oldHandle);
        native.CollectedOnNextCollect =
        [
            new ScriptReferenceCollectedIdentity(
                TableOwnerId,
                77,
                TypeId,
                LayoutId,
                oldHandleValue),
        ];
        var target = new AdoptReference(TypeId + 1);
        target.BindAcaciaReference(EntityBits, TableOwnerId, 88, TypeId + 1, LayoutId + 1);

        ScriptReferenceRuntime.WriteScriptReferenceField(
            CreateScript(),
            "Root",
            expectedPreviousReferenceId: 77,
            target);

        Assert.Equal(TableOwnerId, native.LastTargetOwnerId);
        Assert.Equal(88UL, native.LastTargetReferenceId);
        Assert.Equal(1, native.ApplyCalls);
        Assert.Empty(native.LastMutation!.Nodes);
        Assert.Equal(77UL, ReadRid(native.LastMutation.Patches[0].ExpectedPrevious));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | 88,
            ReadRid(native.LastMutation.Patches[0].DetachedReplacement));
        Assert.True(old.AcaciaReferenceAttachment.IsCollected);
        Assert.True(target.AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(1, native.CollectCalls);
    }

    [Fact]
    public void CollectedAssignment_FailsBeforeNativeMutation()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var collected = new AdoptReference(TypeId);
        collected.BindAcaciaReference(EntityBits, TableOwnerId, 77, TypeId, LayoutId);
        collected.InvalidateAcaciaReference(EntityBits, TableOwnerId, 77, TypeId, LayoutId);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteScriptReferenceField(
                CreateScript(),
                "Root",
                expectedPreviousReferenceId: 0,
                collected));

        Assert.Equal(0, native.ApplyCalls);
    }

    [Fact]
    public unsafe void LifecycleDrainage_ExactInvalidatesAndFreesNativeOwnedHandle()
    {
        var reference = new AdoptReference(TypeId);
        reference.BindAcaciaReference(EntityBits, TableOwnerId, 77, TypeId, LayoutId);
        ManagedGCHandle handle = ManagedGCHandle.Alloc(reference);
        var collected = new FfiScriptReferenceCollected
        {
            TableOwnerId = TableOwnerId,
            ReferenceId = 77,
            ConcreteTypeId = TypeId,
            LayoutId = LayoutId,
            GcHandle = HandleValue(handle),
        };

        int status = ScriptBridge.InvokeReferencesCollected(
            EntityBits,
            (nint)(&collected),
            1);

        Assert.Equal((int)StatusCode.Ok, status);
        Assert.True(reference.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void ZeroNodeNoTableMutation_ReturnsZeroAndSkipsCollection()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var writer = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        writer.AddReferencePatch("Root", expectedPreviousReferenceId: 0, replacement: null);

        ulong tableOwnerId = ScriptReferenceRuntime.SubmitCapturedMutation(
            CreateScript(),
            writer.Finish());

        Assert.Equal(0UL, tableOwnerId);
        Assert.Equal(1, native.ApplyCalls);
        Assert.Equal(0, native.CollectCalls);
        Assert.Equal(0, native.RollbackCalls);
        Assert.Equal(2U, native.LastResult!.Token.Flags);
        Assert.Equal(88, Unsafe.SizeOf<FfiScriptReferenceMutationToken>());
    }

    [Fact]
    public void ScriptMutationFieldRead_UsesExactTwoCallSnapshot()
    {
        using var native = new AdoptionNativeBridge
        {
            ScriptMutationFieldBytes = [4, 8, 15, 16, 23, 42],
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        byte[] bytes = ScriptReferenceRuntime.ReadScriptMutationFieldBytes(
            CreateScript(),
            "Items");

        Assert.Equal(new byte[] { 4, 8, 15, 16, 23, 42 }, bytes);
        Assert.Equal(2, native.ScriptMutationFieldCalls);
    }

    [Fact]
    public void ZeroNodeNoTableMutation_PreservesTokenForValidationRollback()
    {
        using var native = new AdoptionNativeBridge { AddUnexpectedAdoptedIdentity = true };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var writer = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        writer.AddReferencePatch("Root", expectedPreviousReferenceId: 0, replacement: null);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.SubmitCapturedMutation(CreateScript(), writer.Finish()));

        Assert.Equal(1, native.RollbackCalls);
        Assert.Equal(2U, native.LastRollbackToken.Flags);
        Assert.Equal(0, native.CollectCalls);
    }

    [Fact]
    public void CapturedMutation_RejectsDifferentSourceIdentityBeforeNativeCall()
    {
        using var native = new AdoptionNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var writer = new ScriptReferenceMutationWriter(EntityBits + 1, requiredTableOwnerId: 0);
        writer.AddReferencePatch("Root", expectedPreviousReferenceId: 0, replacement: null);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.SubmitCapturedMutation(CreateScript(), writer.Finish()));

        Assert.Equal(0, native.ApplyCalls);
    }

    private static ulong ReadRid(ImmutableArray<byte> blob) =>
        BinaryPrimitives.ReadUInt64LittleEndian(blob.AsSpan());

    private static ScriptReferenceAdoptionTestScript CreateScript()
    {
        ScriptRuntime.RegisterManagedScriptFactory<ScriptReferenceAdoptionTestScript>(
            ScriptTypeId,
            typeof(ScriptReferenceAdoptionTestScript).FullName!,
            callbackMask: 0,
            static () => new ScriptReferenceAdoptionTestScript());
        return new ScriptReferenceAdoptionTestScript
        {
            Entity = new EntityRef(new Entity { Bits = EntityBits }),
        };
    }

    private static ulong HandleValue(ManagedGCHandle handle)
    {
        IntPtr pointer = ManagedGCHandle.ToIntPtr(handle);
        return IntPtr.Size == 8
            ? unchecked((ulong)pointer.ToInt64())
            : unchecked((uint)pointer.ToInt32());
    }

    private class AdoptReference : IAcaciaReferenceObject
    {
        private readonly ulong _typeId;
        private ReferenceAttachment _attachment;

        internal AdoptReference(ulong typeId)
        {
            _typeId = typeId;
        }

        internal object? Child { get; set; }
        internal bool ThrowOnClear { get; set; }
        internal int ClearCalls { get; private set; }

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public virtual void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
            writer.BeginPayload(_typeId, 8, []);
            writer.WriteFixedReference(0, Child);
        }

        public void ClearAcaciaReferenceScratch()
        {
            ClearCalls++;
            if (ThrowOnClear)
                throw new InvalidOperationException("injected scratch clear failure");
            Child = null;
        }

        public virtual void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Bind(entityBits, tableOwnerId, referenceId, typeId, layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Invalidate(entityBits, tableOwnerId, referenceId, typeId, layoutId);
        }
    }

    private sealed class NoBindReference : AdoptReference
    {
        internal NoBindReference(ulong typeId)
            : base(typeId)
        {
        }

        public override void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }
    }

    private sealed class AdoptionNativeBridge : IScriptReferenceNativeBridge, IDisposable
    {
        private ScriptReferenceMutationResult? _lastResult;

        internal int FailInstallCall { get; set; }
        internal int WrongConcreteTypeIndex { get; set; } = -1;
        internal int CorruptRollbackConcreteTypeIndex { get; set; } = -1;
        internal bool AddUnexpectedAdoptedIdentity { get; set; }
        internal int ApplyCalls { get; private set; }
        internal int InstallCalls { get; private set; }
        internal int RollbackCalls { get; private set; }
        internal int CollectCalls { get; private set; }
        internal int ScriptMutationFieldCalls { get; private set; }
        internal ulong LastTargetOwnerId { get; private set; }
        internal ulong LastTargetReferenceId { get; private set; }
        internal ScriptReferenceCapturedMutation? LastMutation { get; private set; }
        internal ScriptReferenceMutationResult? LastResult => _lastResult;
        internal ScriptReferenceMutationToken LastRollbackToken { get; private set; }
        internal Dictionary<ulong, ulong> InstalledHandles { get; } = new();
        internal ScriptReferenceCollectedIdentity[] CollectedOnNextCollect { get; set; } = [];
        internal byte[] ScriptMutationFieldBytes { get; set; } = [];

        public string? TakeLastErrorDetail() => null;

        public StatusCode Resolve(
            ScriptReferenceResolveRequest request,
            out ScriptReferenceResolvedView view)
        {
            view = default;
            return StatusCode.InternalError;
        }

        public StatusCode TryInstallGcHandle(
            ulong entityBits,
            ScriptReferenceResolvedView view,
            ulong candidateGcHandle,
            out ulong winnerGcHandle)
        {
            InstallCalls++;
            if (FailInstallCall == InstallCalls)
            {
                winnerGcHandle = 0;
                return StatusCode.InternalError;
            }
            InstalledHandles.Add(view.ReferenceId, candidateGcHandle);
            winnerGcHandle = candidateGcHandle;
            return StatusCode.Ok;
        }

        public StatusCode GetScriptMutationField(
            ulong entityBits,
            ulong scriptTypeId,
            string fieldName,
            byte[]? destination,
            out int requiredLength)
        {
            ScriptMutationFieldCalls++;
            requiredLength = ScriptMutationFieldBytes.Length;
            if (destination is not null)
            {
                if (destination.Length < ScriptMutationFieldBytes.Length)
                    return StatusCode.InvalidArgument;
                ScriptMutationFieldBytes.CopyTo(destination, 0);
            }
            return StatusCode.Ok;
        }

        public StatusCode GetTableRevision(
            ulong entityBits,
            ulong tableOwnerId,
            out ulong revision)
        {
            revision = 0;
            return StatusCode.InternalError;
        }

        public StatusCode GetFixedBlob(
            ReferenceAttachment attachment,
            out ScriptReferenceFixedBlobView view)
        {
            view = default;
            return StatusCode.InternalError;
        }

        public StatusCode GetDynamicField(
            ReferenceAttachment attachment,
            string fieldName,
            byte[]? destination,
            out int requiredLength)
        {
            requiredLength = 0;
            return StatusCode.InternalError;
        }

        public StatusCode SetDynamicField(
            ReferenceAttachment attachment,
            string fieldName,
            ReadOnlySpan<byte> value) =>
            StatusCode.InternalError;

        public StatusCode ApplyMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            out ScriptReferenceMutationResult? result)
        {
            ApplyCalls++;
            LastMutation = mutation;
            var adopted = new ScriptReferenceAdoptedIdentity[mutation.Nodes.Length];
            for (int index = 0; index < adopted.Length; index++)
            {
                ulong concreteTypeId = mutation.Nodes[index].ConcreteTypeId;
                if (index == WrongConcreteTypeIndex)
                    concreteTypeId++;
                adopted[index] = new ScriptReferenceAdoptedIdentity(
                    TableOwnerId,
                    checked(100UL + (ulong)index),
                    concreteTypeId,
                    checked(LayoutId + (ulong)index));
            }
            if (AddUnexpectedAdoptedIdentity)
            {
                adopted =
                [
                    .. adopted,
                    new ScriptReferenceAdoptedIdentity(TableOwnerId, 100, TypeId, LayoutId),
                ];
            }
            bool noTable = mutation.Nodes.Length == 0 && mutation.ExternalTableOwnerId == 0;
            uint flags = noTable ? 2U : mutation.Nodes.Length == 0 ? 0U : 1U;
            ulong firstReferenceId = mutation.Nodes.Length == 0 ? 0UL : 100UL;
            ulong tableOwnerId = mutation.ExternalTableOwnerId == 0
                ? TableOwnerId
                : mutation.ExternalTableOwnerId;
            _lastResult = new ScriptReferenceMutationResult(
                new ScriptReferenceMutationToken(
                    tableOwnerId,
                    PostRevision: 2,
                    SourceOwnerTypeId: source.OwnerTypeId,
                    SourceReferenceId: source.ReferenceId,
                    PrePayloadFingerprintLow: 11,
                    PrePayloadFingerprintHigh: 12,
                    PostPayloadFingerprintLow: 13,
                    PostPayloadFingerprintHigh: 14,
                    FirstReferenceId: firstReferenceId,
                    NodeCount: checked((uint)mutation.Nodes.Length),
                    SourceOwnerKind: source.OwnerKind,
                    Flags: flags),
                adopted);
            ulong encodedTarget = ReadRid(mutation.Patches[0].DetachedReplacement);
            LastTargetOwnerId = tableOwnerId;
            LastTargetReferenceId = (encodedTarget & ScriptReferenceGraphCapture.AttachedReferenceMarker) != 0
                ? encodedTarget & ~ScriptReferenceGraphCapture.AttachedReferenceMarker
                : encodedTarget == 0
                    ? 0
                    : checked(firstReferenceId + encodedTarget - 1);
            result = _lastResult;
            return StatusCode.Ok;
        }

        public StatusCode RollbackMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            ScriptReferenceMutationToken token,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            RollbackCalls++;
            LastRollbackToken = token;
            if (token.NodeCount == 0)
            {
                collected = [];
                return StatusCode.Ok;
            }
            ScriptReferenceAdoptedIdentity[] adopted = _lastResult!.Adopted;
            collected = new ScriptReferenceCollectedIdentity[adopted.Length];
            for (int index = 0; index < adopted.Length; index++)
            {
                ScriptReferenceAdoptedIdentity identity = adopted[index];
                InstalledHandles.Remove(identity.ReferenceId, out ulong handle);
                ulong concreteTypeId = index == CorruptRollbackConcreteTypeIndex
                    ? checked(identity.ConcreteTypeId + 1)
                    : identity.ConcreteTypeId;
                collected[index] = new ScriptReferenceCollectedIdentity(
                    identity.TableOwnerId,
                    identity.ReferenceId,
                    concreteTypeId,
                    identity.LayoutId,
                    handle);
            }
            return StatusCode.Ok;
        }

        public StatusCode Collect(
            ulong entityBits,
            ulong tableOwnerId,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            CollectCalls++;
            collected = CollectedOnNextCollect;
            CollectedOnNextCollect = [];
            return StatusCode.Ok;
        }

        public void Dispose()
        {
            foreach (ulong handleValue in InstalledHandles.Values)
            {
                ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(IntPtr.Size == 8
                    ? new IntPtr(unchecked((long)handleValue))
                    : new IntPtr(unchecked((int)(uint)handleValue)));
                handle.Free();
            }
            InstalledHandles.Clear();
        }
    }
}

internal sealed class ScriptReferenceAdoptionTestScript : AcaciaScript
{
}
