using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Shared;
using static Acacia.Engine.AcaciaScript;

namespace Acacia.Engine;

[System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed partial class AggregateRootWriteBatch
{
    private const byte FixedStorage = 0;
    private const byte DynamicStorage = 1;
    private const byte FixedKind = byte.MaxValue;
    private const byte ScalarKind = 0;
    private const byte ArrayKind = 1;
    private const byte ListKind = 2;
    private const byte DictionaryKind = 3;
    private const byte SetKind = 4;

    private readonly System.Collections.Generic.List<Entry> _entries = new();
    private readonly System.Collections.Generic.HashSet<string> _names = new(StringComparer.Ordinal);
    private readonly System.Collections.Generic.HashSet<uint> _fieldIds = new();
    private bool _finished;

    internal AggregateRootWriteBatch(AcaciaScript owner)
    {
        _scriptOwner = owner;
    }

    internal AggregateRootWriteBatch(IAcaciaReferenceObject owner)
    {
        _referenceOwner = owner;
    }

    private readonly AcaciaScript? _scriptOwner;
    private readonly IAcaciaReferenceObject? _referenceOwner;

    internal bool IsOwnedBy(AcaciaScript owner) => ReferenceEquals(_scriptOwner, owner);

    internal bool IsOwnedBy(IAcaciaReferenceObject owner) => ReferenceEquals(_referenceOwner, owner);

    internal bool HasSerializedReferences => _entries.Any(static entry => entry.WriteReferenceReplacement is not null);

    internal bool RequiresReferenceMutation => _referenceOwner is not null || HasSerializedReferences;

    public void StageValue<T>(uint fieldId, string name, int offset, byte tag, T value) =>
        StageFixed(fieldId, name, offset, tag, ScriptCollectionCodec<T>.CreateValue(tag).Encode(value));

    public void StageAssetRef<TAsset>(uint fieldId, string name, int offset, AssetRef<TAsset> value)
        where TAsset : Asset => StageFixed(fieldId, name, offset, 17, EncodeGuid(value.Id.Value));

    public void StageNodeRef<TNode>(uint fieldId, string name, int offset, TNode? value)
        where TNode : Node =>
        StageFixed(fieldId, name, offset, 18, EncodeGuid(value is { IsAlive: true } ? value.NodeId.Value : Guid.Empty));

    public void StageComponentRef<TComponent>(uint fieldId, string name, int offset, TComponent? value)
        where TComponent : Component =>
        StageFixed(
            fieldId,
            name,
            offset,
            18,
            EncodeGuid(value is { IsAlive: true } ? value.Node.NodeId.Value : Guid.Empty)
        );

    public void StageSerializedReference<T>(uint fieldId, string name, int offset, T? value)
        where T : class
    {
        RequireSerializedReferenceValue(value, name);
        Add(
            new Entry(
                fieldId,
                FixedStorage,
                FixedKind,
                ScriptReferenceWireEncoding.FixedTagReferenceRid,
                0,
                0,
                checked((ushort)offset),
                name,
                Array.Empty<byte>(),
                writer => writer.WriteReference(value)
            )
        );
    }

    public void StageArraySerializedReferences<T>(uint fieldId, string name, T[]? value)
        where T : class
    {
        T[]? snapshot = value?.ToArray();
        ValidateSerializedReferenceSequence(snapshot, name);
        StageDynamicReference(
            fieldId,
            name,
            ArrayKind,
            elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
            keyTag: 0,
            valueTag: 0,
            writer => WriteSerializedReferenceSequence(writer, snapshot)
        );
    }

    public void StageListSerializedReferences<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
        where T : class
    {
        T[]? snapshot = value?.ToArray();
        ValidateSerializedReferenceSequence(snapshot, name);
        StageDynamicReference(
            fieldId,
            name,
            ListKind,
            elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
            keyTag: 0,
            valueTag: 0,
            writer => WriteSerializedReferenceSequence(writer, snapshot)
        );
    }

    public void StageDictionarySerializedReferences<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode
    )
        where TKey : notnull
        where TValue : class
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateSerializedReferenceKeyCodec(keyTag, keyEncode, keyDecode);
        SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
        if (value is not null)
        {
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(value.Count);
            foreach ((TKey key, TValue itemValue) in value)
            {
                if (key is null)
                    throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                RequireSerializedReferenceValue(itemValue, name);
                entries.Add(new SerializedReferenceDictionaryEntry<TValue>(keyCodec.Encode(key), itemValue));
            }
            entries.Sort(static (left, right) => left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
            for (int left = 0; left < entries.Count; left++)
            {
                for (int right = left + 1; right < entries.Count; right++)
                {
                    if (keyCodec.WireEquals(entries[left].EncodedKey, entries[right].EncodedKey))
                    {
                        throw new InvalidOperationException(
                            $"Dictionary field '{name}' contains duplicate serialized keys."
                        );
                    }
                }
            }
            snapshot = entries.ToArray();
        }

        StageDynamicReference(
            fieldId,
            name,
            DictionaryKind,
            elementTag: 0,
            keyTag,
            valueTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
            writer => WriteSerializedReferenceDictionary(writer, snapshot)
        );
    }

    public void StageHashSetSerializedReferences<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value
    )
        where T : class
    {
        T[]? snapshot = null;
        if (value is not null)
        {
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
            var normalized = new System.Collections.Generic.HashSet<T>(codec.Comparer);
            foreach (T item in value)
            {
                RequireSerializedReferenceValue(item, name);
                _ = normalized.Add(item);
            }
            snapshot = OrderSerializedReferenceSet(normalized);
        }

        StageDynamicReference(
            fieldId,
            name,
            SetKind,
            elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
            keyTag: 0,
            valueTag: 0,
            writer => WriteSerializedReferenceSequence(writer, snapshot)
        );
    }

    public void StageString(uint fieldId, string name, string? value) =>
        StageDynamic(
            fieldId,
            name,
            ScalarKind,
            0,
            0,
            ScriptFieldTagContract.String,
            ScriptReferenceWireEncoding.EncodeNullableString(value)
        );

    public void StageArrayValue<T>(uint fieldId, string name, byte elementTag, T[]? value)
        where T : unmanaged => StageDynamic(fieldId, name, ArrayKind, elementTag, 0, 0, EncodeArrayValuePayload(value));

    public void StageArrayStrings(uint fieldId, string name, string[]? value) =>
        StageDynamic(fieldId, name, ArrayKind, ScriptFieldTagContract.String, 0, 0, EncodeStringArrayPayload(value));

    public void StageArrayAssetRefs<TAsset>(uint fieldId, string name, AssetRef<TAsset>[]? value)
        where TAsset : Asset =>
        StageDynamic(fieldId, name, ArrayKind, 17, 0, 0, EncodeGuidSequence(value, item => item.Id.Value));

    public void StageArrayNodeRefs<TNode>(uint fieldId, string name, TNode[]? value)
        where TNode : Node =>
        StageDynamic(fieldId, name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractNodeElement));

    public void StageArrayComponentRefs<TComponent>(uint fieldId, string name, TComponent[]? value)
        where TComponent : Component =>
        StageDynamic(fieldId, name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractComponentElement));

    public void StageArrayAggregate<T>(uint fieldId, string name, T[]? value, Func<T, byte[]> encode) =>
        StageDynamic(fieldId, name, ArrayKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

    public void StageArrayReferenceAggregate<T>(
        uint fieldId,
        string name,
        T[]? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    )
    {
        T[]? snapshot = value?.ToArray();
        ScriptCollectionCodec<T> codec = CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false);
        StageDynamicReference(
            fieldId,
            name,
            ArrayKind,
            elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
            keyTag: 0,
            valueTag: 0,
            writer => WriteCollectionSequence(writer, snapshot, codec)
        );
    }

    public void StageListValue<T>(
        uint fieldId,
        string name,
        byte elementTag,
        System.Collections.Generic.List<T>? value
    ) => StageDynamic(fieldId, name, ListKind, elementTag, 0, 0, EncodeValuePayloadUnconstrained(value?.ToArray()));

    public void StageListStrings(uint fieldId, string name, System.Collections.Generic.List<string>? value) =>
        StageDynamic(
            fieldId,
            name,
            ListKind,
            ScriptFieldTagContract.String,
            0,
            0,
            EncodeStringArrayPayload(value?.ToArray())
        );

    public void StageListAssetRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value) =>
        StageDynamic(fieldId, name, ListKind, 17, 0, 0, EncodeGuidListPayload(value, AssetRefToGuid<T>));

    public void StageListNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
        where T : Node =>
        StageDynamic(fieldId, name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractNodeElement));

    public void StageListComponentRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
        where T : Component =>
        StageDynamic(fieldId, name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractComponentElement));

    public void StageListAggregate<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.List<T>? value,
        Func<T, byte[]> encode
    ) => StageDynamic(fieldId, name, ListKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

    public void StageListReferenceAggregate<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.List<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    )
    {
        T[]? snapshot = value?.ToArray();
        ScriptCollectionCodec<T> codec = CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false);
        StageDynamicReference(
            fieldId,
            name,
            ListKind,
            elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
            keyTag: 0,
            valueTag: 0,
            writer => WriteCollectionSequence(writer, snapshot, codec)
        );
    }

    public void StageDictionaryValue<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull =>
        StageDictionary(
            fieldId,
            name,
            keyTag,
            valueTag,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateValue(valueTag)
        );

    public void StageDictionaryAssetRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull =>
        StageDictionary(
            fieldId,
            name,
            keyTag,
            17,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>)
        );

    public void StageDictionaryNodeRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull
        where TValue : Node =>
        StageDictionary(
            fieldId,
            name,
            keyTag,
            18,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement)
        );

    public void StageDictionaryComponentRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull
        where TValue : Component =>
        StageDictionary(
            fieldId,
            name,
            keyTag,
            18,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement)
        );

    public void StageDictionaryAggregate<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode,
        Func<TValue, byte[]>? valueEncode,
        Func<byte[], TValue>? valueDecode
    )
        where TKey : notnull =>
        StageDictionary(
            fieldId,
            name,
            keyTag,
            valueTag,
            value,
            CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
            CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false)
        );

    public void StageDictionaryReferenceAggregate<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode,
        AcaciaReferenceValueEncoder<TValue> valueEncode,
        AcaciaReferenceAggregateDecoder<TValue> valueDecode
    )
        where TKey : notnull
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateCollectionRoleCodec(
            keyTag,
            keyEncode,
            keyDecode,
            isHashRole: true
        );
        ScriptCollectionCodec<TValue> valueCodec = CreateReferenceAggregateCollectionRoleCodec(
            valueEncode,
            valueDecode,
            isHashRole: false
        );
        SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
        if (value is not null)
        {
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(value.Count);
            foreach ((TKey key, TValue itemValue) in value)
            {
                if (key is null)
                    throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                entries.Add(new SerializedReferenceDictionaryEntry<TValue>(keyCodec.Encode(key), itemValue));
            }
            entries.Sort(static (left, right) => left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
            for (int left = 0; left < entries.Count; left++)
            {
                for (int right = left + 1; right < entries.Count; right++)
                {
                    if (keyCodec.WireEquals(entries[left].EncodedKey, entries[right].EncodedKey))
                    {
                        throw new InvalidOperationException(
                            $"Dictionary field '{name}' contains duplicate serialized keys."
                        );
                    }
                }
            }
            snapshot = entries.ToArray();
        }

        StageDynamicReference(
            fieldId,
            name,
            DictionaryKind,
            elementTag: 0,
            keyTag,
            valueTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
            writer => WriteReferenceAggregateDictionary(writer, snapshot, valueCodec)
        );
    }

    public void StageHashSetValue<T>(
        uint fieldId,
        string name,
        byte elementTag,
        System.Collections.Generic.HashSet<T>? value
    ) => StageHashSet(fieldId, name, elementTag, value, ScriptCollectionCodec<T>.CreateValue(elementTag));

    public void StageHashSetAssetRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value) =>
        StageHashSet(
            fieldId,
            name,
            17,
            value,
            ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>)
        );

    public void StageHashSetNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value)
        where T : Node =>
        StageHashSet(
            fieldId,
            name,
            18,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveNodeElement<T>,
                ExtractNodeElement,
                requireResolvedHashReferences: true
            )
        );

    public void StageHashSetComponentRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value)
        where T : Component =>
        StageHashSet(
            fieldId,
            name,
            18,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveComponentElement<T>,
                ExtractComponentElement,
                requireResolvedHashReferences: true
            )
        );

    public void StageHashSetAggregate<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value,
        Func<T, byte[]> encode
    ) =>
        StageHashSet(
            fieldId,
            name,
            19,
            value,
            ScriptCollectionCodec<T>.CreateAggregate(
                encode,
                _ => throw new InvalidOperationException("Aggregate-root set staging does not decode elements."),
                requireResolvedHashReferences: true
            )
        );

    public void StageHashSetReferenceAggregate<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    )
    {
        T[]? snapshot = null;
        if (value is not null)
        {
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            snapshot = value.ToArray();
        }
        ScriptCollectionCodec<T> codec = CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: true);
        StageDynamicReference(
            fieldId,
            name,
            SetKind,
            elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
            keyTag: 0,
            valueTag: 0,
            writer => WriteReferenceAggregateSet(writer, snapshot, codec, name)
        );
    }

    internal ScriptReferenceCapturedMutation FinishReferenceMutation()
    {
        RequireOpen();
        if (!RequiresReferenceMutation)
        {
            throw new InvalidOperationException(
                "An aggregate-root batch without RID-bearing leaves must use the native aggregate transaction."
            );
        }
        _finished = true;

        ulong entityBits;
        ulong requiredTableOwnerId;
        if (_scriptOwner is not null)
        {
            entityBits = _scriptOwner.Entity.Bits;
            requiredTableOwnerId = 0;
        }
        else
        {
            ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
            if (!attachment.IsAttached)
            {
                throw new InvalidOperationException(
                    $"An aggregate-root batch requires an attached reference owner; its state is {attachment.State}."
                );
            }
            entityBits = attachment.Entity.Bits;
            requiredTableOwnerId = attachment.TableOwnerId.Value;
        }
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId);
        foreach (Entry entry in _entries)
        {
            int replacementLength = entry.WriteReferenceReplacement is null ? entry.Payload.Length : sizeof(ulong);
            byte[] expected =
                _scriptOwner is not null
                    ? ScriptReferenceRuntime.ReadScriptMutationFieldBytes(_scriptOwner, entry.FieldId, entry.Name)
                : entry.Storage == FixedStorage
                    ? ScriptReferenceRuntime.ReadFixedFieldBytes(
                        _referenceOwner!,
                        entry.FieldId,
                        entry.ExpectedOffset,
                        replacementLength
                    )
                : ScriptReferenceRuntime.ReadDynamicFieldBytes(_referenceOwner!, entry.FieldId, entry.Name);
            if (entry.Storage == FixedStorage)
            {
                if (expected.Length != replacementLength)
                {
                    throw new InvalidOperationException(
                        $"Aggregate-root fixed field '{entry.Name}' expected {expected.Length} bytes, but its declared "
                            + $"tag encodes {replacementLength} bytes."
                    );
                }
            }

            Action<AcaciaReferenceValueWriter> writeReplacement = entry.WriteReferenceReplacement
                ?? (valueWriter => valueWriter.WriteSerializedBytes(entry.Payload));
            writer.AddPatch(
                entry.FieldId,
                entry.Name,
                expected,
                writeReplacement,
                entry.Storage == FixedStorage ? entry.ExpectedOffset : -1
            );
        }
        return writer.Finish();
    }

    internal IReadOnlyList<ScriptBatchFieldWrite> FinishPacketWrites()
    {
        RequireOpen();
        if (_scriptOwner is null)
        {
            throw new InvalidOperationException(
                "Reference-object aggregate-root batches must use the generalized reference mutation path."
            );
        }
        if (HasSerializedReferences)
        {
            throw new InvalidOperationException(
                "RID-bearing aggregate-root batches must use the generalized reference mutation path."
            );
        }
        _finished = true;
        return _entries
            .Select(static entry => new ScriptBatchFieldWrite(
                entry.FieldId,
                entry.Storage == FixedStorage ? entry.ExpectedOffset : -1,
                entry.Payload
            ))
            .ToArray();
    }

    private void StageFixed(uint fieldId, string name, int offset, byte tag, byte[] payload) =>
        Add(
            new Entry(
                fieldId,
                FixedStorage,
                FixedKind,
                tag,
                0,
                0,
                checked((ushort)offset),
                name,
                payload,
                WriteReferenceReplacement: null
            )
        );

    private void StageDynamic(
        uint fieldId,
        string name,
        byte kind,
        byte elementTag,
        byte keyTag,
        byte valueTag,
        byte[] payload
    ) =>
        Add(
            new Entry(
                fieldId,
                DynamicStorage,
                kind,
                elementTag,
                keyTag,
                valueTag,
                0,
                name,
                payload,
                WriteReferenceReplacement: null
            )
        );

    private void StageDynamicReference(
        uint fieldId,
        string name,
        byte kind,
        byte elementTag,
        byte keyTag,
        byte valueTag,
        Action<AcaciaReferenceValueWriter> writeReplacement
    )
    {
        ArgumentNullException.ThrowIfNull(writeReplacement);
        Add(
            new Entry(
                fieldId,
                DynamicStorage,
                kind,
                elementTag,
                keyTag,
                valueTag,
                0,
                name,
                Array.Empty<byte>(),
                writeReplacement
            )
        );
    }

    private void StageDictionary<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec
    )
        where TKey : notnull
    {
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        StageDynamic(
            fieldId,
            name,
            DictionaryKind,
            0,
            keyTag,
            valueTag,
            EncodeDictionaryPayload(value, keyCodec, valueCodec)
        );
    }

    private void StageHashSet<T>(
        uint fieldId,
        string name,
        byte elementTag,
        System.Collections.Generic.HashSet<T>? value,
        ScriptCollectionCodec<T> codec
    )
    {
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        StageDynamic(fieldId, name, SetKind, elementTag, 0, 0, EncodeHashSetPayload(value, codec));
    }

    private static ScriptCollectionCodec<TKey> CreateSerializedReferenceKeyCodec<TKey>(
        byte keyTag,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode
    )
        where TKey : notnull
    {
        if (keyTag == 19)
        {
            if (keyEncode is null || keyDecode is null)
            {
                throw new InvalidOperationException(
                    "An aggregate dictionary key requires both generated codec delegates."
                );
            }
            return ScriptCollectionCodec<TKey>.CreateAggregate(
                keyEncode,
                keyDecode,
                requireResolvedHashReferences: true
            );
        }
        if (keyEncode is not null || keyDecode is not null)
        {
            throw new InvalidOperationException(
                $"Non-aggregate dictionary key tag {keyTag} cannot carry aggregate codec delegates."
            );
        }
        return CreateCollectionRoleCodec<TKey>(keyTag, encode: null, decode: null, isHashRole: true);
    }

    private static void WriteSerializedReferenceSequence<T>(
        AcaciaReferenceValueWriter writer,
        System.Collections.Generic.IReadOnlyList<T>? values
    )
        where T : class
    {
        writer.WriteUnmanaged(values?.Count ?? -1, ScriptReferenceWireEncoding.FixedTagI32);
        if (values is null)
            return;
        for (int index = 0; index < values.Count; index++)
            writer.WriteReference(values[index]);
    }

    private static void WriteCollectionSequence<T>(
        AcaciaReferenceValueWriter writer,
        System.Collections.Generic.IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec
    )
    {
        writer.WriteUnmanaged(values?.Count ?? -1, ScriptReferenceWireEncoding.FixedTagI32);
        if (values is null)
            return;
        for (int index = 0; index < values.Count; index++)
            codec.WriteDetachedValue(writer, values[index]);
    }

    private static void WriteSerializedReferenceDictionary<T>(
        AcaciaReferenceValueWriter writer,
        System.Collections.Generic.IReadOnlyList<SerializedReferenceDictionaryEntry<T>>? entries
    )
        where T : class
    {
        writer.WriteUnmanaged(entries?.Count ?? -1, ScriptReferenceWireEncoding.FixedTagI32);
        if (entries is null)
            return;
        for (int index = 0; index < entries.Count; index++)
        {
            SerializedReferenceDictionaryEntry<T> entry = entries[index];
            writer.WriteSerializedBytes(entry.EncodedKey);
            writer.WriteReference(entry.Value);
        }
    }

    private static void WriteReferenceAggregateDictionary<T>(
        AcaciaReferenceValueWriter writer,
        System.Collections.Generic.IReadOnlyList<SerializedReferenceDictionaryEntry<T>>? entries,
        ScriptCollectionCodec<T> valueCodec
    )
    {
        writer.WriteUnmanaged(entries?.Count ?? -1, ScriptReferenceWireEncoding.FixedTagI32);
        if (entries is null)
            return;
        for (int index = 0; index < entries.Count; index++)
        {
            SerializedReferenceDictionaryEntry<T> entry = entries[index];
            writer.WriteSerializedBytes(entry.EncodedKey);
            valueCodec.WriteDetachedValue(writer, entry.Value!);
        }
    }

    private static void WriteReferenceAggregateSet<T>(
        AcaciaReferenceValueWriter writer,
        System.Collections.Generic.IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec,
        string fieldName
    )
    {
        if (values is null)
        {
            writer.WriteUnmanaged(-1, ScriptReferenceWireEncoding.FixedTagI32);
            return;
        }

        var encoded = new byte[values.Count][];
        for (int index = 0; index < values.Count; index++)
            encoded[index] = codec.EncodeDetachedValue(writer, values[index]);
        Array.Sort(encoded, ScriptReferenceWireEncoding.ByteArrayComparer.Instance);
        for (int index = 1; index < encoded.Length; index++)
        {
            if (codec.WireEquals(encoded[index - 1], encoded[index]))
            {
                throw new InvalidOperationException(
                    $"HashSet field '{fieldName}' contains duplicate serialized elements."
                );
            }
        }
        writer.WriteUnmanaged(encoded.Length, ScriptReferenceWireEncoding.FixedTagI32);
        for (int index = 0; index < encoded.Length; index++)
            writer.WriteSerializedBytes(encoded[index]);
    }

    private static void ValidateSerializedReferenceSequence<T>(
        System.Collections.Generic.IReadOnlyList<T>? values,
        string fieldName
    )
        where T : class
    {
        if (values is null)
            return;
        for (int index = 0; index < values.Count; index++)
            RequireSerializedReferenceValue(values[index], fieldName);
    }

    private static void RequireSerializedReferenceValue<T>(T? value, string fieldName)
        where T : class
    {
        if (value is null)
            return;
        if (ScriptReferenceRuntime.StoredReferenceIdentity(value) is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                $"Aggregate-root field '{fieldName}' contains a reference value that was not processed by the Acacia "
                    + "reference weaver."
            );
        }
        if (reference.AcaciaReferenceAttachment.IsCollected)
        {
            throw new InvalidOperationException(
                $"Collected RID {reference.AcaciaReferenceAttachment.ReferenceId.Value} cannot be staged in "
                    + $"aggregate-root field '{fieldName}'."
            );
        }
    }

    private static T[] OrderSerializedReferenceSet<T>(System.Collections.Generic.IEnumerable<T> values)
        where T : class
    {
        bool hasNull = false;
        var detached = new System.Collections.Generic.List<T>();
        var attached = new System.Collections.Generic.List<SerializedReferenceSetEntry<T>>();
        foreach (T value in values)
        {
            if (value is null)
            {
                hasNull = true;
                continue;
            }
            var reference = (IAcaciaReferenceObject)ScriptReferenceRuntime.StoredReferenceIdentity(value)!;
            ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
            if (attachment.IsDetached)
                detached.Add(value);
            else if (attachment.IsAttached)
                attached.Add(new SerializedReferenceSetEntry<T>(value, attachment));
            else
                throw new InvalidOperationException("A collected reference cannot be serialized in a set.");
        }
        attached.Sort(
            static (left, right) =>
            {
                int comparison = left.Attachment.TableOwnerId.Value.CompareTo(right.Attachment.TableOwnerId.Value);
                if (comparison != 0)
                    return comparison;
                comparison = left.Attachment.ReferenceId.Value.CompareTo(right.Attachment.ReferenceId.Value);
                if (comparison != 0)
                    return comparison;
                comparison = left.Attachment.TypeId.Value.CompareTo(right.Attachment.TypeId.Value);
                return comparison != 0
                    ? comparison
                    : left.Attachment.LayoutId.Value.CompareTo(right.Attachment.LayoutId.Value);
            }
        );

        var ordered = new System.Collections.Generic.List<T>(
            checked((hasNull ? 1 : 0) + detached.Count + attached.Count)
        );
        if (hasNull)
            ordered.Add(null!);
        ordered.AddRange(detached);
        foreach (SerializedReferenceSetEntry<T> entry in attached)
            ordered.Add(entry.Value);
        return ordered.ToArray();
    }

    private void Add(Entry entry)
    {
        RequireOpen();
        if (entry.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(entry), "Aggregate-root field IDs cannot be zero.");
        ArgumentException.ThrowIfNullOrWhiteSpace(entry.Name);
        _ = RuntimeReferenceGuards.StrictUtf8.GetByteCount(entry.Name);
        if (entry.Name.IndexOf('\0') >= 0)
            throw new ArgumentException("Aggregate-root field names cannot contain NUL characters.", nameof(entry));
        if (_names.Contains(entry.Name))
            throw new InvalidOperationException($"Aggregate-root field '{entry.Name}' was staged more than once.");
        if (_fieldIds.Contains(entry.FieldId))
            throw new InvalidOperationException($"Aggregate-root field ID {entry.FieldId} was staged more than once.");
        _names.Add(entry.Name);
        _fieldIds.Add(entry.FieldId);
        _entries.Add(entry);
    }

    private static byte[] EncodeGuid(Guid value)
    {
        byte[] bytes = new byte[16];
        UuidConvert.ToBigEndian(value, bytes);
        return bytes;
    }

    private static byte[] EncodeGuidSequence<T>(
        System.Collections.Generic.IReadOnlyList<T>? values,
        Func<T, Guid> extract
    )
    {
        if (values == null)
            return EncodeGuidArrayPayload(null);
        Guid[] guids = new Guid[values.Count];
        for (int index = 0; index < values.Count; index++)
            guids[index] = extract(values[index]);
        return EncodeGuidArrayPayload(guids);
    }

    private void RequireOpen()
    {
        if (_finished)
            throw new InvalidOperationException("The aggregate-root write batch is already finished.");
    }

    private readonly record struct Entry(
        uint FieldId,
        byte Storage,
        byte Kind,
        byte ElementOrFixedTag,
        byte KeyTag,
        byte ValueTag,
        ushort ExpectedOffset,
        string Name,
        byte[] Payload,
        Action<AcaciaReferenceValueWriter>? WriteReferenceReplacement
    );

    private readonly record struct SerializedReferenceDictionaryEntry<T>(byte[] EncodedKey, T? Value);

    private readonly record struct SerializedReferenceSetEntry<T>(T Value, ReferenceAttachment Attachment)
        where T : class;
}
