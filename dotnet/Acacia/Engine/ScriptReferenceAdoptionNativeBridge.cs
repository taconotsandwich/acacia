using System.Collections.Immutable;
using System.Runtime.CompilerServices;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed partial class FfiScriptReferenceNativeBridge
{
    private const int MutationTokenSize = 88;
    private const uint CreatedTableFlag = 1;
    private const uint NoTableFlag = 2;

    public unsafe StatusCode ApplyMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        out ScriptReferenceMutationResult? result)
    {
        result = null;
        ValidateMutationTokenLayout();
        using MarshalledMutation marshalled = MarshalledMutation.Create(mutation);
        var adopted = new FfiScriptReferenceAdopted[marshalled.Nodes.Length];
        int adoptedCount = 0;
        FfiScriptReferenceMutationToken nativeToken = default;

        fixed (FfiScriptReferenceMutationPatch* patchesPtr = marshalled.Patches)
        fixed (FfiScriptReferenceAdoptNode* nodesPtr = marshalled.Nodes)
        fixed (FfiScriptReferenceAdoptField* fieldsPtr = marshalled.Fields)
        fixed (FfiScriptReferenceAdopted* adoptedPtr = adopted)
        {
            StatusCode status = NativeMethods.acacia_script_reference_apply_mutation(
                new Entity { Bits = source.EntityBits },
                (byte)source.OwnerKind,
                source.OwnerTypeId,
                source.TableOwnerId,
                source.ReferenceId,
                (IntPtr)patchesPtr,
                marshalled.Patches.Length,
                marshalled.Nodes.Length == 0 ? IntPtr.Zero : (IntPtr)nodesPtr,
                marshalled.Nodes.Length,
                marshalled.Fields.Length == 0 ? IntPtr.Zero : (IntPtr)fieldsPtr,
                marshalled.Fields.Length,
                mutation.ExternalTableOwnerId,
                adopted.Length == 0 ? IntPtr.Zero : (IntPtr)adoptedPtr,
                adopted.Length,
                (IntPtr)(&adoptedCount),
                (IntPtr)(&nativeToken));
            if (status != StatusCode.Ok)
                return status;
        }

        if (adoptedCount != adopted.Length)
        {
            throw new InvalidOperationException(
                $"Native reference mutation returned {adoptedCount} identities for {adopted.Length} nodes.");
        }

        ScriptReferenceMutationToken token = ToManaged(nativeToken);
        var identities = new ScriptReferenceAdoptedIdentity[adopted.Length];
        for (int index = 0; index < adopted.Length; index++)
        {
            FfiScriptReferenceAdopted identity = adopted[index];
            identities[index] = new ScriptReferenceAdoptedIdentity(
                identity.TableOwnerId,
                identity.ReferenceId,
                identity.ConcreteTypeId,
                identity.LayoutId);
        }
        result = new ScriptReferenceMutationResult(token, identities);
        return StatusCode.Ok;
    }

    public unsafe StatusCode RollbackMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        ScriptReferenceMutationToken token,
        out ScriptReferenceCollectedIdentity[] collected)
    {
        collected = Array.Empty<ScriptReferenceCollectedIdentity>();
        ValidateMutationTokenLayout();
        ValidateManagedToken(token);
        if (token.NodeCount != checked((uint)mutation.Nodes.Length))
        {
            throw new InvalidOperationException(
                $"Mutation rollback token count {token.NodeCount} does not match {mutation.Nodes.Length} captured nodes.");
        }

        using MarshalledMutation marshalled = MarshalledMutation.Create(mutation);
        FfiScriptReferenceMutationToken nativeToken = ToNative(token);
        int requiredCount = 0;
        fixed (FfiScriptReferenceMutationPatch* patchesPtr = marshalled.Patches)
        {
            StatusCode status = NativeMethods.acacia_script_reference_rollback_mutation(
                new Entity { Bits = source.EntityBits },
                (byte)source.OwnerKind,
                source.OwnerTypeId,
                source.TableOwnerId,
                source.ReferenceId,
                (IntPtr)patchesPtr,
                marshalled.Patches.Length,
                (IntPtr)(&nativeToken),
                IntPtr.Zero,
                collected_capacity: 0,
                (IntPtr)(&requiredCount));
            if (status != StatusCode.Ok)
                return status;

            int expectedCount = checked((int)token.NodeCount);
            if (requiredCount != expectedCount)
            {
                throw new InvalidOperationException(
                    $"Mutation rollback queried {requiredCount} collected identities for a token containing {expectedCount} nodes.");
            }

            var nativeCollected = new FfiScriptReferenceCollected[requiredCount];
            int collectedCount = 0;
            if (nativeCollected.Length == 0)
            {
                FfiScriptReferenceCollected sentinel = default;
                status = NativeMethods.acacia_script_reference_rollback_mutation(
                    new Entity { Bits = source.EntityBits },
                    (byte)source.OwnerKind,
                    source.OwnerTypeId,
                    source.TableOwnerId,
                    source.ReferenceId,
                    (IntPtr)patchesPtr,
                    marshalled.Patches.Length,
                    (IntPtr)(&nativeToken),
                    (IntPtr)(&sentinel),
                    collected_capacity: 0,
                    (IntPtr)(&collectedCount));
            }
            else
            {
                fixed (FfiScriptReferenceCollected* collectedPtr = nativeCollected)
                {
                    status = NativeMethods.acacia_script_reference_rollback_mutation(
                        new Entity { Bits = source.EntityBits },
                        (byte)source.OwnerKind,
                        source.OwnerTypeId,
                        source.TableOwnerId,
                        source.ReferenceId,
                        (IntPtr)patchesPtr,
                        marshalled.Patches.Length,
                        (IntPtr)(&nativeToken),
                        (IntPtr)collectedPtr,
                        nativeCollected.Length,
                        (IntPtr)(&collectedCount));
                }
            }
            if (status != StatusCode.Ok)
                return status;
            if (collectedCount != nativeCollected.Length)
            {
                throw new InvalidOperationException(
                    $"Mutation rollback returned {collectedCount} identities after querying {nativeCollected.Length}.");
            }
            collected = CopyCollected(nativeCollected, collectedCount);
            return StatusCode.Ok;
        }
    }

    public unsafe StatusCode Collect(
        ulong entityBits,
        ulong tableOwnerId,
        out ScriptReferenceCollectedIdentity[] collected)
    {
        collected = Array.Empty<ScriptReferenceCollectedIdentity>();
        int requiredCount = 0;
        StatusCode status = NativeMethods.acacia_script_reference_collect(
            new Entity { Bits = entityBits },
            tableOwnerId,
            IntPtr.Zero,
            collected_capacity: 0,
            (IntPtr)(&requiredCount));
        if (status != StatusCode.Ok)
            return status;
        if (requiredCount == 0)
            return StatusCode.Ok;
        if (requiredCount < 0)
        {
            throw new InvalidOperationException(
                "Native reference collection capacity query returned a negative required count.");
        }

        var nativeCollected = new FfiScriptReferenceCollected[requiredCount];
        int collectedCount = 0;
        fixed (FfiScriptReferenceCollected* collectedPtr = nativeCollected)
        {
            status = NativeMethods.acacia_script_reference_collect(
                new Entity { Bits = entityBits },
                tableOwnerId,
                (IntPtr)collectedPtr,
                nativeCollected.Length,
                (IntPtr)(&collectedCount));
        }
        if (status != StatusCode.Ok)
            return status;
        collected = CopyCollected(nativeCollected, collectedCount);
        return StatusCode.Ok;
    }

    private static ScriptReferenceMutationToken ToManaged(
        FfiScriptReferenceMutationToken token)
    {
        if (token.Reserved != 0)
            throw new InvalidOperationException("Native reference mutation token reserved bytes were non-zero.");
        if (token.SourceOwnerKind > (uint)ScriptReferenceOwnerKind.Reference)
            throw new InvalidOperationException("Native reference mutation token contained an unknown source owner kind.");
        var managed = new ScriptReferenceMutationToken(
            token.TableOwnerId,
            token.PostRevision,
            token.SourceOwnerTypeId,
            token.SourceReferenceId,
            token.PrePayloadFingerprintLow,
            token.PrePayloadFingerprintHigh,
            token.PostPayloadFingerprintLow,
            token.PostPayloadFingerprintHigh,
            token.FirstReferenceId,
            token.NodeCount,
            (ScriptReferenceOwnerKind)token.SourceOwnerKind,
            token.Flags);
        ValidateManagedToken(managed);
        return managed;
    }

    private static FfiScriptReferenceMutationToken ToNative(
        ScriptReferenceMutationToken token)
    {
        ValidateManagedToken(token);
        return new FfiScriptReferenceMutationToken
        {
            TableOwnerId = token.TableOwnerId,
            PostRevision = token.PostRevision,
            SourceOwnerTypeId = token.SourceOwnerTypeId,
            SourceReferenceId = token.SourceReferenceId,
            PrePayloadFingerprintLow = token.PrePayloadFingerprintLow,
            PrePayloadFingerprintHigh = token.PrePayloadFingerprintHigh,
            PostPayloadFingerprintLow = token.PostPayloadFingerprintLow,
            PostPayloadFingerprintHigh = token.PostPayloadFingerprintHigh,
            FirstReferenceId = token.FirstReferenceId,
            NodeCount = token.NodeCount,
            SourceOwnerKind = (uint)token.SourceOwnerKind,
            Flags = token.Flags,
            Reserved = 0,
        };
    }

    private static void ValidateManagedToken(ScriptReferenceMutationToken token)
    {
        if (token.TableOwnerId == 0 || token.PostRevision == 0 || token.SourceOwnerTypeId == 0)
            throw new InvalidOperationException("Reference mutation token contains an incomplete owner identity.");
        if (token.Flags is not 0 and not CreatedTableFlag and not NoTableFlag)
            throw new InvalidOperationException("Reference mutation token contains unsupported flags.");
        switch (token.SourceOwnerKind)
        {
            case ScriptReferenceOwnerKind.Script when
                token.SourceReferenceId == 0 &&
                (token.Flags != CreatedTableFlag || token.NodeCount != 0) &&
                (token.Flags != NoTableFlag || token.NodeCount == 0):
                break;
            case ScriptReferenceOwnerKind.Reference when
                token.SourceReferenceId != 0 &&
                token.SourceReferenceId <= ReferenceAttachment.MaxReferenceId &&
                token.Flags == 0:
                break;
            case ScriptReferenceOwnerKind.Script:
                throw new InvalidOperationException("Script mutation token contains a source RID.");
            case ScriptReferenceOwnerKind.Reference:
                throw new InvalidOperationException("Reference-owner mutation token contains an invalid source RID or created-table flag.");
            default:
                throw new InvalidOperationException("Reference mutation token contains an unknown source owner kind.");
        }

        if (token.NodeCount == 0)
        {
            if (token.FirstReferenceId != 0)
                throw new InvalidOperationException("Zero-node mutation token contains a first adopted RID.");
            return;
        }
        if (token.NodeCount > int.MaxValue ||
            token.FirstReferenceId == 0 ||
            token.FirstReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException("Reference mutation token contains an invalid adopted RID range.");
        }
        ulong lastReferenceId = checked(token.FirstReferenceId + token.NodeCount - 1UL);
        if (lastReferenceId > ReferenceAttachment.MaxReferenceId)
            throw new InvalidOperationException("Reference mutation token adopted RID range exceeds the supported maximum.");
    }

    private static void ValidateMutationTokenLayout()
    {
        if (Unsafe.SizeOf<FfiScriptReferenceMutationToken>() != MutationTokenSize)
        {
            throw new InvalidOperationException(
                $"Generated reference mutation token is {Unsafe.SizeOf<FfiScriptReferenceMutationToken>()} bytes; expected {MutationTokenSize}.");
        }
    }

    private static ScriptReferenceCollectedIdentity[] CopyCollected(
        FfiScriptReferenceCollected[] nativeCollected,
        int collectedCount)
    {
        if (collectedCount < 0 || collectedCount > nativeCollected.Length)
        {
            throw new InvalidOperationException(
                $"Native reference collection returned invalid count {collectedCount} for capacity {nativeCollected.Length}.");
        }
        var collected = new ScriptReferenceCollectedIdentity[collectedCount];
        for (int index = 0; index < collectedCount; index++)
        {
            FfiScriptReferenceCollected item = nativeCollected[index];
            collected[index] = new ScriptReferenceCollectedIdentity(
                item.TableOwnerId,
                item.ReferenceId,
                item.ConcreteTypeId,
                item.LayoutId,
                item.GcHandle);
        }
        return collected;
    }

    private sealed class MarshalledMutation : IDisposable
    {
        private readonly PinnedBufferSet _pins;

        private MarshalledMutation(
            FfiScriptReferenceMutationPatch[] patches,
            FfiScriptReferenceAdoptNode[] nodes,
            FfiScriptReferenceAdoptField[] fields,
            PinnedBufferSet pins)
        {
            Patches = patches;
            Nodes = nodes;
            Fields = fields;
            _pins = pins;
        }

        internal FfiScriptReferenceMutationPatch[] Patches { get; }

        internal FfiScriptReferenceAdoptNode[] Nodes { get; }

        internal FfiScriptReferenceAdoptField[] Fields { get; }

        internal static MarshalledMutation Create(ScriptReferenceCapturedMutation mutation)
        {
            ArgumentNullException.ThrowIfNull(mutation);
            if (mutation.Patches.IsDefaultOrEmpty)
                throw new InvalidOperationException("A reference mutation must contain at least one patch.");
            if (mutation.Nodes.IsDefault)
                throw new InvalidOperationException("A reference mutation contains an uninitialized node array.");

            var pins = new PinnedBufferSet();
            try
            {
                var patches = new FfiScriptReferenceMutationPatch[mutation.Patches.Length];
                string? previousPatchName = null;
                for (int index = 0; index < patches.Length; index++)
                {
                    ScriptReferenceCapturedPatch patch = mutation.Patches[index]
                        ?? throw new InvalidOperationException("A reference mutation contains a null patch.");
                    ValidateName(patch.FieldName, "patch field name");
                    if (previousPatchName is not null &&
                        StringComparer.Ordinal.Compare(previousPatchName, patch.FieldName) >= 0)
                    {
                        throw new InvalidOperationException("Reference mutation patches must have unique ordinally sorted field names.");
                    }
                    if (patch.ExpectedPrevious.IsDefault || patch.DetachedReplacement.IsDefault)
                        throw new InvalidOperationException($"Reference mutation patch '{patch.FieldName}' contains uninitialized bytes.");

                    byte[] nameBytes = Encode(patch.FieldName, "fieldName");
                    patches[index] = new FfiScriptReferenceMutationPatch
                    {
                        NamePtr = pins.Pin(nameBytes),
                        NameLen = nameBytes.Length,
                        ExpectedPtr = pins.PinCopy(patch.ExpectedPrevious),
                        ExpectedLen = patch.ExpectedPrevious.Length,
                        ReplacementPtr = pins.PinCopy(patch.DetachedReplacement),
                        ReplacementLen = patch.DetachedReplacement.Length,
                    };
                    previousPatchName = patch.FieldName;
                }

                int fieldCount = 0;
                foreach (ScriptReferenceCapturedMutationNode node in mutation.Nodes)
                {
                    if (node is null || node.DynamicFields.IsDefault)
                        throw new InvalidOperationException("A reference mutation contains an invalid captured node.");
                    fieldCount = checked(fieldCount + node.DynamicFields.Length);
                }

                var nodes = new FfiScriptReferenceAdoptNode[mutation.Nodes.Length];
                var fields = new FfiScriptReferenceAdoptField[fieldCount];
                int fieldIndex = 0;
                for (int nodeIndex = 0; nodeIndex < nodes.Length; nodeIndex++)
                {
                    ScriptReferenceCapturedMutationNode node = mutation.Nodes[nodeIndex];
                    if (node.LocalReferenceId != checked(nodeIndex + 1) ||
                        node.Reference is null ||
                        node.ConcreteTypeId == 0 ||
                        node.FixedBlob.IsDefault)
                    {
                        throw new InvalidOperationException($"Reference mutation local node {nodeIndex + 1} is incomplete.");
                    }
                    nodes[nodeIndex] = new FfiScriptReferenceAdoptNode
                    {
                        ConcreteTypeId = node.ConcreteTypeId,
                        FixedPtr = pins.PinCopy(node.FixedBlob),
                        FixedLen = node.FixedBlob.Length,
                        DynamicFieldStart = checked((uint)fieldIndex),
                        DynamicFieldCount = checked((uint)node.DynamicFields.Length),
                    };

                    string? previousFieldName = null;
                    foreach (ScriptReferenceCapturedMutationField field in node.DynamicFields)
                    {
                        if (field is null || field.Data.IsDefault)
                            throw new InvalidOperationException($"Reference mutation local node {node.LocalReferenceId} contains an invalid dynamic field.");
                        ValidateName(field.FieldName, "dynamic field name");
                        if (previousFieldName is not null &&
                            StringComparer.Ordinal.Compare(previousFieldName, field.FieldName) >= 0)
                        {
                            throw new InvalidOperationException(
                                $"Reference mutation local node {node.LocalReferenceId} dynamic fields must have unique ordinally sorted names.");
                        }
                        byte[] nameBytes = Encode(field.FieldName, "dynamicFieldName");
                        fields[fieldIndex++] = new FfiScriptReferenceAdoptField
                        {
                            NamePtr = pins.Pin(nameBytes),
                            NameLen = nameBytes.Length,
                            DataPtr = pins.PinCopy(field.Data),
                            DataLen = field.Data.Length,
                        };
                        previousFieldName = field.FieldName;
                    }
                }
                if (fieldIndex != fields.Length)
                    throw new InvalidOperationException("Reference mutation dynamic field flattening produced an inconsistent count.");

                return new MarshalledMutation(patches, nodes, fields, pins);
            }
            catch
            {
                pins.Dispose();
                throw;
            }
        }

        public void Dispose() => _pins.Dispose();

        private static void ValidateName(string fieldName, string description)
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
            if (fieldName.IndexOf('\0') >= 0)
                throw new InvalidOperationException($"Reference mutation {description} contains a NUL character.");
        }
    }

    private sealed class PinnedBufferSet : IDisposable
    {
        private readonly List<ManagedGCHandle> _handles = new();

        internal IntPtr PinCopy(ImmutableArray<byte> buffer)
        {
            if (buffer.IsDefault)
                throw new InvalidOperationException("Cannot marshal an uninitialized immutable byte buffer.");
            return Pin(buffer.AsSpan().ToArray());
        }

        internal IntPtr Pin(byte[] buffer)
        {
            ArgumentNullException.ThrowIfNull(buffer);
            if (buffer.Length == 0)
                return IntPtr.Zero;
            ManagedGCHandle handle = ManagedGCHandle.Alloc(
                buffer,
                System.Runtime.InteropServices.GCHandleType.Pinned);
            _handles.Add(handle);
            return handle.AddrOfPinnedObject();
        }

        public void Dispose()
        {
            foreach (ManagedGCHandle handle in _handles)
            {
                if (handle.IsAllocated)
                    handle.Free();
            }
            _handles.Clear();
        }
    }
}
