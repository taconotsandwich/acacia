using Xunit;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

public sealed class ScriptReferenceRuntimeTests : IDisposable
{
    private const ulong TypeId = 0x0123_4567_89AB_CDEF;
    private const string TypeName = "Acacia.Engine.Tests.TestReference";
    private const ulong EntityBits = 0x0000_0002_0000_0001;
    private const ulong ScriptTypeId = 0x1111_2222_3333_4444;
    private const ulong TableOwnerId = 17;
    private const ulong ReferenceId = 23;
    private const ulong LayoutId = 31;
    private static readonly Func<object> TestFactory = static () => new TestReference();

    public ScriptReferenceRuntimeTests()
    {
        ScriptThread.MarkCurrent();
        ScriptReferenceRuntime.ResetForTests();
    }

    public void Dispose()
    {
        ScriptReferenceRuntime.ResetForTests();
    }

    [Fact]
    public void ReferenceAttachment_BindsOnceAndInvalidatesOnlyExactIdentity()
    {
        ReferenceAttachment detached = default;
        Assert.Equal(ReferenceAttachmentState.Detached, detached.State);
        Assert.True(detached.IsDetached);

        ReferenceAttachment attached = detached.Bind(
            entityBits: 0x0000_0002_0000_0001,
            tableOwnerId: 17,
            referenceId: 23,
            typeId: TypeId,
            layoutId: 31);

        Assert.True(attached.IsAttached);
        Assert.Equal(0x0000_0002_0000_0001UL, attached.EntityBits);
        Assert.Equal(17UL, attached.TableOwnerId);
        Assert.Equal(23UL, attached.ReferenceId);
        Assert.Equal(TypeId, attached.TypeId);
        Assert.Equal(31UL, attached.LayoutId);
        Assert.Throws<InvalidOperationException>(() => attached.Bind(1, 2, 3, 4, 5));

        Assert.Throws<InvalidOperationException>(() =>
            attached.Invalidate(attached.EntityBits + 1, 17, 23, TypeId, 31));
        Assert.Throws<InvalidOperationException>(() =>
            attached.Invalidate(attached.EntityBits, 18, 23, TypeId, 31));
        Assert.Throws<InvalidOperationException>(() =>
            attached.Invalidate(attached.EntityBits, 17, 24, TypeId, 31));
        Assert.Throws<InvalidOperationException>(() =>
            attached.Invalidate(attached.EntityBits, 17, 23, TypeId + 1, 31));
        Assert.Throws<InvalidOperationException>(() =>
            attached.Invalidate(attached.EntityBits, 17, 23, TypeId, 32));

        ReferenceAttachment collected = attached.Invalidate(
            attached.EntityBits,
            attached.TableOwnerId,
            attached.ReferenceId,
            attached.TypeId,
            attached.LayoutId);

        Assert.True(collected.IsCollected);
        Assert.Equal(attached.EntityBits, collected.EntityBits);
        Assert.Equal(attached.ReferenceId, collected.ReferenceId);
        Assert.Throws<InvalidOperationException>(() =>
            collected.Invalidate(
                collected.EntityBits,
                collected.TableOwnerId,
                collected.ReferenceId,
                collected.TypeId,
                collected.LayoutId));
        Assert.Throws<InvalidOperationException>(() => collected.Bind(1, 2, 3, 4, 5));
    }

    [Fact]
    public void NativeReferenceViews_MatchNaturalAbiLayout()
    {
        int pointerSize = IntPtr.Size;
        Assert.Equal(
            pointerSize == 8 ? 56 : 48,
            System.Runtime.InteropServices.Marshal.SizeOf<FfiScriptReferenceView>());
        Assert.Equal(
            pointerSize == 8 ? 24 : 16,
            System.Runtime.InteropServices.Marshal.SizeOf<FfiScriptReferenceBlobView>());
        Assert.Equal(
            40,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiScriptReferenceView>(
                nameof(FfiScriptReferenceView.CanonicalTypeNamePtr)).ToInt32());
        Assert.Equal(
            pointerSize == 8 ? 48 : 44,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiScriptReferenceView>(
                nameof(FfiScriptReferenceView.CanonicalTypeNameLen)).ToInt32());
        Assert.Equal(
            pointerSize == 8 ? 16 : 8,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiScriptReferenceBlobView>(
                nameof(FfiScriptReferenceBlobView.Revision)).ToInt32());
    }

    [Fact]
    public void ReferenceAttachment_RejectsInvalidAttachedIdentity()
    {
        ReferenceAttachment detached = default;

        Assert.Throws<ArgumentOutOfRangeException>(() => detached.Bind(0, 1, 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => detached.Bind(1, 0, 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => detached.Bind(1, 1, 0, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            detached.Bind(1, 1, ReferenceAttachment.MaxReferenceId + 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => detached.Bind(1, 1, 1, 0, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => detached.Bind(1, 1, 1, 1, 0));
        Assert.Throws<InvalidOperationException>(() => detached.Invalidate(1, 1, 1, 1, 1));
    }

    [Fact]
    public void FactoryRegistry_CreatesDetachedReferenceWithoutReflection()
    {
        ScriptReferenceRuntime.RegisterFactory(TypeId, TypeName, TestFactory);

        ReferenceFactoryResult first = ScriptReferenceRuntime.Create(TypeId, TypeName);
        ReferenceFactoryResult second = ScriptReferenceRuntime.Create(TypeId, TypeName);

        Assert.Equal(ReferenceFactoryStatus.Created, first.Status);
        Assert.True(first.Found);
        Assert.IsType<TestReference>(first.Reference);
        Assert.True(first.Reference!.AcaciaReferenceAttachment.IsDetached);
        Assert.NotSame(first.Reference, second.Reference);
        Assert.Equal(1, ScriptReferenceRuntime.RegisteredFactoryCount);

        first.Reference.BindAcaciaReference(9, 11, 13, TypeId, 17);
        Assert.True(first.Reference.AcaciaReferenceAttachment.IsAttached);
        first.Reference.InvalidateAcaciaReference(9, 11, 13, TypeId, 17);
        Assert.True(first.Reference.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void FactoryRegistry_ReturnsExplicitMissingFactoryResult()
    {
        Assert.Equal(
            ReferenceFactoryStatus.MissingFactory,
            default(ReferenceFactoryResult).Status);
        Assert.False(default(ReferenceFactoryResult).Found);

        ReferenceFactoryResult result = ScriptReferenceRuntime.Create(TypeId, TypeName);

        Assert.Equal(ReferenceFactoryStatus.MissingFactory, result.Status);
        Assert.False(result.Found);
        Assert.Null(result.Reference);
    }

    [Fact]
    public void FactoryRegistry_AllowsOnlyExactDuplicateRegistration()
    {
        RegisterFactoryFromRepeatedBootstrapCallSite();
        RegisterFactoryFromRepeatedBootstrapCallSite();

        Assert.Equal(1, ScriptReferenceRuntime.RegisteredFactoryCount);
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterFactory(
                TypeId,
                TypeName,
                static () => new OtherReference()));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterFactory(
                TypeId,
                "Acacia.Engine.Tests.OtherReference",
                static () => new OtherReference()));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterFactory(
                TypeId + 1,
                TypeName,
                static () => new OtherReference()));
    }

    [Fact]
    public void FactoryRegistry_RequiresExactLookupPair()
    {
        ScriptReferenceRuntime.RegisterFactory(TypeId, TypeName, TestFactory);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.Create(TypeId, "Acacia.Engine.Tests.OtherReference"));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.Create(TypeId + 1, TypeName));
    }

    [Fact]
    public void FactoryRegistry_ResetReleasesRegisteredFactories()
    {
        ScriptReferenceRuntime.RegisterFactory(TypeId, TypeName, TestFactory);

        ScriptReferenceRuntime.ResetForTests();

        Assert.Equal(0, ScriptReferenceRuntime.RegisteredFactoryCount);
        Assert.Equal(
            ReferenceFactoryStatus.MissingFactory,
            ScriptReferenceRuntime.Create(TypeId, TypeName).Status);
    }

    [Fact]
    public void FactoryRegistry_RejectsUnwovenFactoryProduct()
    {
        ScriptReferenceRuntime.RegisterFactory(
            TypeId,
            TypeName,
            static () => new object());

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.Create(TypeId, TypeName));
        Assert.Contains(nameof(IAcaciaReferenceObject), error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void ResolveScriptField_NullRidStillValidatesNativeContractWithoutCreatingShell()
    {
        using var native = new FakeNativeBridge { View = default };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        IAcaciaReferenceObject? result = ScriptReferenceRuntime.ResolveScriptField(
            EntityBits,
            ScriptTypeId,
            "Current",
            ReferenceFieldRole.Fixed,
            aggregatePath: null,
            targetReferenceId: 0);

        Assert.Null(result);
        Assert.Equal(1, native.ResolveCalls);
        Assert.Equal(0, native.InstallCalls);
        Assert.Equal(ScriptReferenceOwnerKind.Script, native.LastRequest.SourceOwnerKind);
        Assert.Equal(0UL, native.LastRequest.SourceTableOwnerId);
        Assert.Equal(0UL, native.LastRequest.SourceReferenceId);
    }

    [Fact]
    public void ResolveScriptField_InstallsOneShellAndReusesNativeWinner()
    {
        using var native = new FakeNativeBridge { View = ResolvedView() };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        int factoryCalls = 0;
        ScriptReferenceRuntime.RegisterFactory(
            TypeId,
            TypeName,
            () =>
            {
                factoryCalls++;
                return new TestReference();
            });

        IAcaciaReferenceObject? first = ResolveFromScript();
        IAcaciaReferenceObject? second = ResolveFromScript();

        Assert.NotNull(first);
        Assert.Same(first, second);
        Assert.Equal(1, factoryCalls);
        Assert.Equal(1, native.InstallCalls);
        AssertExactAttachment(first!, ReferenceAttachmentState.Attached);
    }

    [Fact]
    public void ResolveScriptField_CasLoserInvalidatesCandidateAndUsesExistingWinner()
    {
        var winner = new TestReference();
        winner.BindAcaciaReference(EntityBits, TableOwnerId, ReferenceId, TypeId, LayoutId);
        ManagedGCHandle winnerHandle = ManagedGCHandle.Alloc(winner);
        try
        {
            ulong winnerHandleValue = HandleValue(winnerHandle);
            using var native = new FakeNativeBridge
            {
                View = ResolvedView(),
                ForcedWinnerHandle = winnerHandleValue,
            };
            ScriptReferenceRuntime.SetNativeBridgeForTests(native);
            TestReference? candidate = null;
            ScriptReferenceRuntime.RegisterFactory(
                TypeId,
                TypeName,
                () => candidate = new TestReference());

            IAcaciaReferenceObject? resolved = ResolveFromScript();

            Assert.Same(winner, resolved);
            Assert.NotNull(candidate);
            AssertExactAttachment(candidate!, ReferenceAttachmentState.Collected);
            Assert.NotEqual(winnerHandleValue, native.LastCandidateHandle);
        }
        finally
        {
            winnerHandle.Free();
        }
    }

    [Fact]
    public void ResolveScriptField_RejectsNoOpFactoryProductBeforeHandleInstall()
    {
        using var native = new FakeNativeBridge { View = ResolvedView() };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var forged = new NoOpReference();
        ScriptReferenceRuntime.RegisterFactory(TypeId, TypeName, () => forged);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(ResolveFromScript);

        Assert.Contains("does not exactly match", error.Message, StringComparison.Ordinal);
        Assert.True(forged.AcaciaReferenceAttachment.IsDetached);
        Assert.Equal(0, native.InstallCalls);
    }

    [Fact]
    public void ResolveScriptField_RejectsNoOpInvalidationWhenCandidateLosesCas()
    {
        var winner = new TestReference();
        winner.BindAcaciaReference(EntityBits, TableOwnerId, ReferenceId, TypeId, LayoutId);
        ManagedGCHandle winnerHandle = ManagedGCHandle.Alloc(winner);
        try
        {
            using var native = new FakeNativeBridge
            {
                View = ResolvedView(),
                ForcedWinnerHandle = HandleValue(winnerHandle),
            };
            ScriptReferenceRuntime.SetNativeBridgeForTests(native);
            var forged = new NoOpInvalidationReference();
            ScriptReferenceRuntime.RegisterFactory(TypeId, TypeName, () => forged);

            InvalidOperationException error = Assert.Throws<InvalidOperationException>(ResolveFromScript);

            Assert.Contains("does not exactly match", error.Message, StringComparison.Ordinal);
            Assert.True(forged.AcaciaReferenceAttachment.IsAttached);
            Assert.Equal(1, native.InstallCalls);
        }
        finally
        {
            winnerHandle.Free();
        }
    }

    [Fact]
    public void ResolveScriptField_ValidatesExistingHandleAttachmentExactly()
    {
        var stale = new TestReference();
        stale.BindAcaciaReference(EntityBits, TableOwnerId + 1, ReferenceId, TypeId, LayoutId);
        ManagedGCHandle staleHandle = ManagedGCHandle.Alloc(stale);
        try
        {
            using var native = new FakeNativeBridge
            {
                View = ResolvedView(HandleValue(staleHandle)),
            };
            ScriptReferenceRuntime.SetNativeBridgeForTests(native);

            InvalidOperationException error = Assert.Throws<InvalidOperationException>(ResolveFromScript);

            Assert.Contains("does not exactly match", error.Message, StringComparison.Ordinal);
            Assert.Equal(0, native.InstallCalls);
        }
        finally
        {
            staleHandle.Free();
        }
    }

    [Fact]
    public void ResolveReferenceField_ForwardsExactSourceAttachmentIdentity()
    {
        var source = new TestReference();
        source.BindAcaciaReference(EntityBits, TableOwnerId, referenceId: 7, TypeId, LayoutId);
        using var native = new FakeNativeBridge { View = default };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        IAcaciaReferenceObject? result = ScriptReferenceRuntime.ResolveReferenceField(
            source,
            "Child",
            ReferenceFieldRole.DynamicValue,
            "Nested.Child",
            targetReferenceId: 0);

        Assert.Null(result);
        Assert.Equal(ScriptReferenceOwnerKind.Reference, native.LastRequest.SourceOwnerKind);
        Assert.Equal(EntityBits, native.LastRequest.EntityBits);
        Assert.Equal(TableOwnerId, native.LastRequest.SourceTableOwnerId);
        Assert.Equal(7UL, native.LastRequest.SourceReferenceId);
        Assert.Equal(TypeId, native.LastRequest.SourceOwnerTypeId);
    }

    [Fact]
    public void ResolveReferenceField_RejectsTargetFromForeignTableOwner()
    {
        var source = new TestReference();
        source.BindAcaciaReference(EntityBits, TableOwnerId, referenceId: 7, TypeId, LayoutId);
        using var native = new FakeNativeBridge
        {
            View = ResolvedView() with { TableOwnerId = TableOwnerId + 1 },
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ResolveReferenceField(
                source,
                "Child",
                ReferenceFieldRole.Fixed,
                aggregatePath: null,
                ReferenceId));

        Assert.Contains("different reference table owner", error.Message, StringComparison.Ordinal);
        Assert.Equal(0, native.InstallCalls);
    }

    [Fact]
    public void ResolveScriptField_MissingFactoryWarnsOnceAndReturnsNull()
    {
        using var native = new FakeNativeBridge { View = ResolvedView() };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var warnings = new List<string>();
        ScriptReferenceRuntime.SetWarningSinkForTests(warnings.Add);

        Assert.Null(ResolveFromScript());
        Assert.Null(ResolveFromScript());

        string warning = Assert.Single(warnings);
        Assert.Contains(TypeName, warning, StringComparison.Ordinal);
        Assert.Contains($"0x{TypeId:X16}", warning, StringComparison.Ordinal);
        Assert.Equal(0, native.InstallCalls);
    }

    [Fact]
    public void FixedValueAccess_CachesPointerOnlyForExactRevision()
    {
        TestReference source = AttachedReference();
        using var firstBlob = new PinnedBytes(16);
        using var secondBlob = new PinnedBytes(16);
        BitConverter.TryWriteBytes(firstBlob.Bytes.AsSpan(4), 1234);
        BitConverter.TryWriteBytes(secondBlob.Bytes.AsSpan(4), 5678);
        using var native = new FakeNativeBridge
        {
            TableRevision = 7,
            FixedBlobView = firstBlob.View(revision: 7),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(1234, ScriptReferenceRuntime.ReadFixedValue<int>(source, 4, serializedTypeTag: 1));
        Assert.Equal(1234, ScriptReferenceRuntime.ReadFixedValue<int>(source, 4, serializedTypeTag: 1));
        Assert.Equal(2, native.RevisionCalls);
        Assert.Equal(1, native.FixedBlobCalls);

        native.TableRevision = 8;
        native.FixedBlobView = secondBlob.View(revision: 8);

        Assert.Equal(5678, ScriptReferenceRuntime.ReadFixedValue<int>(source, 4, serializedTypeTag: 1));
        Assert.Equal(3, native.RevisionCalls);
        Assert.Equal(2, native.FixedBlobCalls);
        Assert.Equal(source.AcaciaReferenceAttachment, native.LastStorageAttachment);
    }

    [Fact]
    public void FixedValueWrite_UsesRevisionBoundedMutableBlob()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(8);
        using var native = new FakeNativeBridge
        {
            TableRevision = 3,
            FixedBlobView = blob.View(revision: 3),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        ScriptReferenceRuntime.WriteFixedValue(
            source,
            offset: 2,
            value: 0x1020_3040,
            serializedTypeTag: 1);

        Assert.Equal(0x1020_3040, BitConverter.ToInt32(blob.Bytes, 2));
        Assert.Equal(1, native.RevisionCalls);
        Assert.Equal(1, native.FixedBlobCalls);
    }

    [Fact]
    public void FixedValueAccess_BoundsChecksAndResetsCachedPointer()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        BitConverter.TryWriteBytes(blob.Bytes, 91);
        using var native = new FakeNativeBridge
        {
            TableRevision = 5,
            FixedBlobView = blob.View(revision: 5),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 1, serializedTypeTag: 1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ScriptReferenceRuntime.WriteFixedValue(
                source,
                offset: -1,
                value: (byte)1,
                serializedTypeTag: 12));

        Assert.Equal(91, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(3, native.FixedBlobCalls);
    }

    [Fact]
    public void FixedReferenceIdRead_RejectsOutOfRangeWireValue()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(sizeof(ulong));
        BitConverter.TryWriteBytes(blob.Bytes, ReferenceAttachment.MaxReferenceId + 1);
        using var native = new FakeNativeBridge
        {
            TableRevision = 2,
            FixedBlobView = blob.View(revision: 2),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedReferenceId(source, offset: 0));

        Assert.Contains("exceeds", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void GenericFixedValueAccess_RejectsRidTagAndWidthMismatchBeforeFfi()
    {
        TestReference source = AttachedReference();
        using var native = new FakeNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        InvalidOperationException ridError = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.WriteFixedValue(
                source,
                offset: 0,
                value: 1UL,
                serializedTypeTag: 20));
        InvalidOperationException widthError = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<long>(
                source,
                offset: 0,
                serializedTypeTag: 1));

        Assert.Contains("RID fields", ridError.Message, StringComparison.Ordinal);
        Assert.Contains("width", widthError.Message, StringComparison.Ordinal);
        Assert.Equal(0, native.RevisionCalls);
    }

    [Fact]
    public void FieldStorage_RejectsDetachedAndCollectedObjectsBeforeFfi()
    {
        using var native = new FakeNativeBridge();
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        var detached = new TestReference();
        TestReference collected = AttachedReference();
        collected.InvalidateAcaciaReference(
            EntityBits,
            TableOwnerId,
            ReferenceId,
            TypeId,
            LayoutId);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(detached, offset: 0, serializedTypeTag: 1));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadDynamicFieldBytes(collected, "Values"));

        Assert.Equal(0, native.RevisionCalls);
        Assert.Equal(0, native.FixedBlobCalls);
        Assert.Equal(0, native.DynamicGetCalls);
    }

    [Fact]
    public void FixedValueAccess_RevisionFailureZerosCacheBeforeRetry()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        BitConverter.TryWriteBytes(blob.Bytes, 42);
        using var native = new FakeNativeBridge
        {
            TableRevision = 9,
            FixedBlobView = blob.View(revision: 9),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(42, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        native.RevisionStatus = StatusCode.ReferenceOwnerMismatch;

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));

        Assert.Contains("stale or foreign", error.Message, StringComparison.Ordinal);
        native.RevisionStatus = StatusCode.Ok;
        Assert.Equal(42, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(2, native.FixedBlobCalls);
    }

    [Fact]
    public void FixedValueAccess_RejectsRevisionDriftAndInvalidPointerView()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        using var native = new FakeNativeBridge
        {
            TableRevision = 4,
            FixedBlobView = blob.View(revision: 5),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));

        native.FixedBlobView = new ScriptReferenceFixedBlobView(
            IntPtr.Zero,
            Length: 4,
            Revision: 4);
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(2, native.FixedBlobCalls);
    }

    [Fact]
    public void DynamicFieldAccess_UsesTwoCallCopyAndAtomicSetResetsFixedCache()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        BitConverter.TryWriteBytes(blob.Bytes, 12);
        using var native = new FakeNativeBridge
        {
            TableRevision = 6,
            FixedBlobView = blob.View(revision: 6),
            DynamicBytes = new byte[] { 1, 2, 3 },
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(12, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(
            new byte[] { 1, 2, 3 },
            ScriptReferenceRuntime.ReadDynamicFieldBytes(source, "Values"));
        Assert.Equal(2, native.DynamicGetCalls);

        ScriptReferenceRuntime.WriteDynamicFieldBytes(
            source,
            "Values",
            new byte[] { 8, 9 });

        Assert.Equal(new byte[] { 8, 9 }, native.DynamicBytes);
        Assert.Equal(1, native.DynamicSetCalls);
        Assert.Equal(12, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(2, native.FixedBlobCalls);
    }

    [Fact]
    public void DynamicFieldFailureResetsFixedCache()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        BitConverter.TryWriteBytes(blob.Bytes, 77);
        using var native = new FakeNativeBridge
        {
            TableRevision = 10,
            FixedBlobView = blob.View(revision: 10),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(77, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        native.DynamicGetStatus = StatusCode.ReferenceLayoutMismatch;

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadDynamicFieldBytes(source, "Values"));

        Assert.Contains("reference layout", error.Message, StringComparison.Ordinal);
        native.DynamicGetStatus = StatusCode.Ok;
        Assert.Equal(77, ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1));
        Assert.Equal(2, native.FixedBlobCalls);
    }

    [Fact]
    public void DynamicFieldName_RejectsInvalidUtf8BeforeNativeDispatch()
    {
        TestReference source = AttachedReference();

        ArgumentException error = Assert.Throws<ArgumentException>(() =>
            ScriptReferenceRuntime.ReadDynamicFieldBytes(source, "\uD800"));

        Assert.Contains("valid UTF-8", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void FieldStorage_RejectsOffThreadAccessBeforeFfi()
    {
        TestReference source = AttachedReference();
        using var blob = new PinnedBytes(4);
        using var native = new FakeNativeBridge
        {
            TableRevision = 1,
            FixedBlobView = blob.View(revision: 1),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        Exception? observed = null;
        var thread = new Thread(() =>
        {
            try
            {
                ScriptReferenceRuntime.ReadFixedValue<int>(source, offset: 0, serializedTypeTag: 1);
            }
            catch (Exception error)
            {
                observed = error;
            }
        });

        thread.Start();
        thread.Join();

        InvalidOperationException error = Assert.IsType<InvalidOperationException>(observed);
        Assert.Contains("script thread", error.Message, StringComparison.Ordinal);
        Assert.Equal(0, native.RevisionCalls);
        Assert.Equal(0, native.FixedBlobCalls);
    }

    [Fact]
    public void FieldStorage_RechecksExactAttachmentAfterEveryNativeCall()
    {
        ReferenceAttachment expected = AttachedReference().AcaciaReferenceAttachment;
        ReferenceAttachment foreign = default(ReferenceAttachment).Bind(
            EntityBits,
            TableOwnerId + 1,
            ReferenceId,
            TypeId,
            LayoutId);
        var source = new FlappingAttachmentReference(expected, foreign, stableReads: 2);
        using var native = new FakeNativeBridge { TableRevision = 1 };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadFixedValue<int>(
                source,
                offset: 0,
                serializedTypeTag: 1));

        Assert.Contains("attachment changed", error.Message, StringComparison.Ordinal);
        Assert.Equal(1, native.RevisionCalls);
        Assert.Equal(0, native.FixedBlobCalls);
    }

    [Fact]
    public void ResolveScriptField_RejectsOffThreadAccessBeforeFfi()
    {
        using var native = new FakeNativeBridge { View = default };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        Exception? observed = null;
        var thread = new Thread(() =>
        {
            try
            {
                ResolveFromScript();
            }
            catch (Exception error)
            {
                observed = error;
            }
        });

        thread.Start();
        thread.Join();

        InvalidOperationException error = Assert.IsType<InvalidOperationException>(observed);
        Assert.Contains("script thread", error.Message, StringComparison.Ordinal);
        Assert.Equal(0, native.ResolveCalls);
    }

    [Theory]
    [InlineData(11, "target RID does not exist")]
    [InlineData(12, "stale or foreign")]
    [InlineData(13, "declared reference contract")]
    [InlineData(14, "concrete reference type")]
    [InlineData(15, "reference layout")]
    public void NativeFailure_MapsStrictReferenceStatuses(int statusValue, string expected)
    {
        var status = (StatusCode)statusValue;
        InvalidOperationException error = ScriptReferenceRuntime.NativeFailure("resolution", status);

        Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        Assert.Contains(status.ToString(), error.Message, StringComparison.Ordinal);
    }

    private static IAcaciaReferenceObject? ResolveFromScript() =>
        ScriptReferenceRuntime.ResolveScriptField(
            EntityBits,
            ScriptTypeId,
            "Current",
            ReferenceFieldRole.Fixed,
            aggregatePath: null,
            ReferenceId);

    private static ScriptReferenceResolvedView ResolvedView(ulong gcHandle = 0) =>
        new(TableOwnerId, ReferenceId, TypeId, LayoutId, gcHandle, TypeName);

    private static TestReference AttachedReference()
    {
        var reference = new TestReference();
        reference.BindAcaciaReference(
            EntityBits,
            TableOwnerId,
            ReferenceId,
            TypeId,
            LayoutId);
        return reference;
    }

    private static void AssertExactAttachment(
        IAcaciaReferenceObject reference,
        ReferenceAttachmentState state)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        Assert.Equal(state, attachment.State);
        Assert.Equal(EntityBits, attachment.EntityBits);
        Assert.Equal(TableOwnerId, attachment.TableOwnerId);
        Assert.Equal(ReferenceId, attachment.ReferenceId);
        Assert.Equal(TypeId, attachment.TypeId);
        Assert.Equal(LayoutId, attachment.LayoutId);
    }

    private static ulong HandleValue(ManagedGCHandle handle)
    {
        IntPtr pointer = ManagedGCHandle.ToIntPtr(handle);
        return IntPtr.Size == 8
            ? unchecked((ulong)pointer.ToInt64())
            : unchecked((uint)pointer.ToInt32());
    }

    private sealed class TestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Invalidate(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }
    }

    private sealed class OtherReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Invalidate(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }
    }

    private sealed class NoOpReference : IAcaciaReferenceObject
    {
        public ReferenceAttachment AcaciaReferenceAttachment => default;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
        }

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }
    }

    private sealed class NoOpInvalidationReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }
    }

    private sealed class FlappingAttachmentReference : IAcaciaReferenceObject
    {
        private readonly ReferenceAttachment _initial;
        private readonly ReferenceAttachment _replacement;
        private readonly int _stableReads;
        private int _reads;

        internal FlappingAttachmentReference(
            ReferenceAttachment initial,
            ReferenceAttachment replacement,
            int stableReads)
        {
            _initial = initial;
            _replacement = replacement;
            _stableReads = stableReads;
        }

        public ReferenceAttachment AcaciaReferenceAttachment =>
            ++_reads <= _stableReads ? _initial : _replacement;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
        }
    }

    private sealed class FakeNativeBridge : IScriptReferenceNativeBridge, IDisposable
    {
        private readonly List<ManagedGCHandle> _ownedHandles = new();

        internal ScriptReferenceResolvedView View { get; set; }
        internal StatusCode ResolveStatus { get; set; } = StatusCode.Ok;
        internal StatusCode InstallStatus { get; set; } = StatusCode.Ok;
        internal ulong ForcedWinnerHandle { get; set; }
        internal int ResolveCalls { get; private set; }
        internal int InstallCalls { get; private set; }
        internal int RevisionCalls { get; private set; }
        internal int FixedBlobCalls { get; private set; }
        internal int DynamicGetCalls { get; private set; }
        internal int DynamicSetCalls { get; private set; }
        internal ulong LastCandidateHandle { get; private set; }
        internal ScriptReferenceResolveRequest LastRequest { get; private set; }
        internal ReferenceAttachment LastStorageAttachment { get; private set; }
        internal StatusCode RevisionStatus { get; set; } = StatusCode.Ok;
        internal StatusCode FixedBlobStatus { get; set; } = StatusCode.Ok;
        internal StatusCode DynamicGetStatus { get; set; } = StatusCode.Ok;
        internal StatusCode DynamicSetStatus { get; set; } = StatusCode.Ok;
        internal ulong TableRevision { get; set; } = 1;
        internal ScriptReferenceFixedBlobView FixedBlobView { get; set; }
        internal byte[] DynamicBytes { get; set; } = Array.Empty<byte>();

        public string? TakeLastErrorDetail() => null;

        public StatusCode Resolve(
            ScriptReferenceResolveRequest request,
            out ScriptReferenceResolvedView view)
        {
            ResolveCalls++;
            LastRequest = request;
            view = ResolveStatus == StatusCode.Ok ? View : default;
            return ResolveStatus;
        }

        public StatusCode TryInstallGcHandle(
            ulong entityBits,
            ScriptReferenceResolvedView view,
            ulong candidateGcHandle,
            out ulong winnerGcHandle)
        {
            InstallCalls++;
            LastCandidateHandle = candidateGcHandle;
            if (InstallStatus != StatusCode.Ok)
            {
                winnerGcHandle = 0;
                return InstallStatus;
            }

            winnerGcHandle = ForcedWinnerHandle == 0
                ? candidateGcHandle
                : ForcedWinnerHandle;
            View = View with { GcHandle = winnerGcHandle };
            if (winnerGcHandle == candidateGcHandle)
            {
                _ownedHandles.Add(ManagedGCHandle.FromIntPtr(HandlePointer(winnerGcHandle)));
            }
            return StatusCode.Ok;
        }

        public StatusCode GetScriptMutationField(
            ulong entityBits,
            ulong scriptTypeId,
            string fieldName,
            byte[]? destination,
            out int requiredLength)
        {
            requiredLength = 0;
            return StatusCode.InternalError;
        }

        public StatusCode GetTableRevision(
            ulong entityBits,
            ulong tableOwnerId,
            out ulong revision)
        {
            RevisionCalls++;
            revision = RevisionStatus == StatusCode.Ok ? TableRevision : 0;
            return RevisionStatus;
        }

        public StatusCode GetFixedBlob(
            ReferenceAttachment attachment,
            out ScriptReferenceFixedBlobView view)
        {
            FixedBlobCalls++;
            LastStorageAttachment = attachment;
            view = FixedBlobStatus == StatusCode.Ok ? FixedBlobView : default;
            return FixedBlobStatus;
        }

        public StatusCode GetDynamicField(
            ReferenceAttachment attachment,
            string fieldName,
            byte[]? destination,
            out int requiredLength)
        {
            DynamicGetCalls++;
            LastStorageAttachment = attachment;
            requiredLength = DynamicGetStatus == StatusCode.Ok ? DynamicBytes.Length : 0;
            if (DynamicGetStatus != StatusCode.Ok)
                return DynamicGetStatus;
            if (destination is not null)
            {
                if (destination.Length < DynamicBytes.Length)
                    return StatusCode.InvalidArgument;
                DynamicBytes.CopyTo(destination, 0);
            }
            return StatusCode.Ok;
        }

        public StatusCode SetDynamicField(
            ReferenceAttachment attachment,
            string fieldName,
            ReadOnlySpan<byte> value)
        {
            DynamicSetCalls++;
            LastStorageAttachment = attachment;
            if (DynamicSetStatus == StatusCode.Ok)
                DynamicBytes = value.ToArray();
            return DynamicSetStatus;
        }

        public StatusCode ApplyMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            out ScriptReferenceMutationResult? result)
        {
            result = null;
            return StatusCode.InternalError;
        }

        public StatusCode RollbackMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            ScriptReferenceMutationToken token,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            collected = Array.Empty<ScriptReferenceCollectedIdentity>();
            return StatusCode.InternalError;
        }

        public StatusCode Collect(
            ulong entityBits,
            ulong tableOwnerId,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            collected = Array.Empty<ScriptReferenceCollectedIdentity>();
            return StatusCode.Ok;
        }

        public void Dispose()
        {
            foreach (ManagedGCHandle handle in _ownedHandles)
            {
                if (handle.IsAllocated)
                    handle.Free();
            }
            _ownedHandles.Clear();
        }

        private static IntPtr HandlePointer(ulong handleValue) => IntPtr.Size == 8
            ? new IntPtr(unchecked((long)handleValue))
            : new IntPtr(unchecked((int)(uint)handleValue));
    }

    private sealed class PinnedBytes : IDisposable
    {
        private ManagedGCHandle _handle;

        internal byte[] Bytes { get; }

        internal PinnedBytes(int length)
        {
            Bytes = new byte[length];
            _handle = ManagedGCHandle.Alloc(Bytes, System.Runtime.InteropServices.GCHandleType.Pinned);
        }

        internal ScriptReferenceFixedBlobView View(ulong revision) =>
            new(_handle.AddrOfPinnedObject(), Bytes.Length, revision);

        public void Dispose()
        {
            if (_handle.IsAllocated)
                _handle.Free();
        }
    }

    private static void RegisterFactoryFromRepeatedBootstrapCallSite()
    {
        ScriptReferenceRuntime.RegisterFactory(
            TypeId,
            TypeName,
            static () => new TestReference());
    }
}
