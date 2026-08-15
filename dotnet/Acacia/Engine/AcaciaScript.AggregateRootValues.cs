using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public abstract partial class AcaciaScript {

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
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

        internal bool IsOwnedBy(AcaciaScript owner) =>
            ReferenceEquals(_scriptOwner, owner);

        internal bool IsOwnedBy(IAcaciaReferenceObject owner) =>
            ReferenceEquals(_referenceOwner, owner);

        internal bool HasSerializedReferences =>
            _entries.Any(static entry => entry.WriteReferenceReplacement is not null);

        internal bool RequiresReferenceMutation =>
            _referenceOwner is not null || HasSerializedReferences;

        public void StageValue<T>(uint fieldId, string name, int offset, byte tag, T value)
            => StageFixed(fieldId, name, offset, tag, ScriptCollectionCodec<T>.CreateValue(tag).Encode(value));

        public void StageAssetRef<TAsset>(uint fieldId, string name, int offset, AssetRef<TAsset> value)
            where TAsset : Asset
            => StageFixed(fieldId, name, offset, 17, EncodeGuid(value.Id.Value));

        public void StageNodeRef<TNode>(uint fieldId, string name, int offset, TNode? value)
            where TNode : Node
            => StageFixed(
                fieldId,
                name,
                offset,
                18,
                EncodeGuid(value is { IsAlive: true } ? value.Id.Value : Guid.Empty));

        public void StageComponentRef<TComponent>(uint fieldId, string name, int offset, TComponent? value)
            where TComponent : Component
            => StageFixed(
                fieldId,
                name,
                offset,
                18,
                EncodeGuid(value is { IsAlive: true } ? value.Node.Id.Value : Guid.Empty));

        public void StageSerializedReference<T>(uint fieldId, string name, int offset, T? value)
            where T : class
        {
            RequireSerializedReferenceValue(value, name);
            Add(new Entry(
                fieldId,
                FixedStorage,
                FixedKind,
                ScriptReferenceWireEncoding.FixedTagReferenceRid,
                0,
                0,
                checked((ushort)offset),
                name,
                Array.Empty<byte>(),
                writer => writer.WriteReference(value)));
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
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageListSerializedReferences<T>(
            uint fieldId,
            string name,
            System.Collections.Generic.List<T>? value)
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
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageDictionarySerializedReferences<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode)
            where TKey : notnull
            where TValue : class
        {
            ScriptCollectionCodec<TKey> keyCodec = CreateSerializedReferenceKeyCodec(
                keyTag,
                keyEncode,
                keyDecode);
            SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(
                    value.Count);
                foreach ((TKey key, TValue itemValue) in value)
                {
                    if (key is null)
                        throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                    RequireSerializedReferenceValue(itemValue, name);
                    entries.Add(new SerializedReferenceDictionaryEntry<TValue>(
                        keyCodec.Encode(key),
                        itemValue));
                }
                entries.Sort(static (left, right) =>
                    left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
                for (int left = 0; left < entries.Count; left++)
                {
                    for (int right = left + 1; right < entries.Count; right++)
                    {
                        if (keyCodec.WireEquals(
                                entries[left].EncodedKey,
                                entries[right].EncodedKey))
                        {
                            throw new InvalidOperationException(
                                $"Dictionary field '{name}' contains duplicate serialized keys.");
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
                writer => WriteSerializedReferenceDictionary(writer, snapshot));
        }

        public void StageHashSetSerializedReferences<T>(
            uint fieldId,
            string name,
            System.Collections.Generic.HashSet<T>? value)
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
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageString(uint fieldId, string name, string? value)
            => StageDynamic(fieldId, name, ScalarKind, 0, 0, 13, EncodeStringPayload(value));

        public void StageArrayValue<T>(uint fieldId, string name, byte elementTag, T[]? value)
            where T : unmanaged
            => StageDynamic(fieldId, name, ArrayKind, elementTag, 0, 0, EncodeArrayValuePayload(value));

        public void StageArrayStrings(uint fieldId, string name, string[]? value)
            => StageDynamic(fieldId, name, ArrayKind, 13, 0, 0, EncodeStringArrayPayload(value));

        public void StageArrayAssetRefs<TAsset>(uint fieldId, string name, AssetRef<TAsset>[]? value)
            where TAsset : Asset
            => StageDynamic(
                fieldId,
                name,
                ArrayKind,
                17,
                0,
                0,
                EncodeGuidSequence(value, item => item.Id.Value));

        public void StageArrayNodeRefs<TNode>(uint fieldId, string name, TNode[]? value)
            where TNode : Node
            => StageDynamic(fieldId, name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractNodeElement));

        public void StageArrayComponentRefs<TComponent>(uint fieldId, string name, TComponent[]? value)
            where TComponent : Component
            => StageDynamic(fieldId, name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractComponentElement));

        public void StageArrayAggregate<T>(uint fieldId, string name, T[]? value, Func<T, byte[]> encode)
            => StageDynamic(fieldId, name, ArrayKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

        public void StageArrayReferenceAggregate<T>(
            uint fieldId,
            string name,
            T[]? value,
            AcaciaReferenceValueEncoder<T> encode,
            AcaciaReferenceAggregateDecoder<T> decode)
        {
            T[]? snapshot = value?.ToArray();
            ScriptCollectionCodec<T> codec =
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false);
            StageDynamicReference(
                fieldId,
                name,
                ArrayKind,
                elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                keyTag: 0,
                valueTag: 0,
                writer => WriteCollectionSequence(writer, snapshot, codec));
        }

        public void StageListValue<T>(
            uint fieldId,
            string name,
            byte elementTag,
            System.Collections.Generic.List<T>? value)
            => StageDynamic(
                fieldId,
                name,
                ListKind,
                elementTag,
                0,
                0,
                EncodeValuePayloadUnconstrained(value?.ToArray()));

        public void StageListStrings(uint fieldId, string name, System.Collections.Generic.List<string>? value)
            => StageDynamic(fieldId, name, ListKind, 13, 0, 0, EncodeStringArrayPayload(value?.ToArray()));

        public void StageListAssetRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
            => StageDynamic(fieldId, name, ListKind, 17, 0, 0, EncodeGuidListPayload(value, AssetRefToGuid<T>));

        public void StageListNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
            where T : Node
            => StageDynamic(fieldId, name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractNodeElement));

        public void StageListComponentRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
            where T : Component
            => StageDynamic(fieldId, name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractComponentElement));

        public void StageListAggregate<T>(
            uint fieldId,
            string name,
            System.Collections.Generic.List<T>? value,
            Func<T, byte[]> encode)
            => StageDynamic(fieldId, name, ListKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

        public void StageListReferenceAggregate<T>(
            uint fieldId,
            string name,
            System.Collections.Generic.List<T>? value,
            AcaciaReferenceValueEncoder<T> encode,
            AcaciaReferenceAggregateDecoder<T> decode)
        {
            T[]? snapshot = value?.ToArray();
            ScriptCollectionCodec<T> codec =
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false);
            StageDynamicReference(
                fieldId,
                name,
                ListKind,
                elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                keyTag: 0,
                valueTag: 0,
                writer => WriteCollectionSequence(writer, snapshot, codec));
        }

        public void StageDictionaryValue<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            byte valueTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            => StageDictionary(
                fieldId,
                name,
                keyTag,
                valueTag,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateValue(valueTag));

        public void StageDictionaryAssetRefs<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            => StageDictionary(
                fieldId,
                name,
                keyTag,
                17,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>));

        public void StageDictionaryNodeRefs<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            where TValue : Node
            => StageDictionary(
                fieldId,
                name,
                keyTag,
                18,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement));

        public void StageDictionaryComponentRefs<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            where TValue : Component
            => StageDictionary(
                fieldId,
                name,
                keyTag,
                18,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement));

        public void StageDictionaryAggregate<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            byte valueTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode,
            Func<TValue, byte[]>? valueEncode,
            Func<byte[], TValue>? valueDecode)
            where TKey : notnull
            => StageDictionary(
                fieldId,
                name,
                keyTag,
                valueTag,
                value,
                CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
                CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false));

        public void StageDictionaryReferenceAggregate<TKey, TValue>(
            uint fieldId,
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode,
            AcaciaReferenceValueEncoder<TValue> valueEncode,
            AcaciaReferenceAggregateDecoder<TValue> valueDecode)
            where TKey : notnull
        {
            ScriptCollectionCodec<TKey> keyCodec = CreateCollectionRoleCodec(
                keyTag,
                keyEncode,
                keyDecode,
                isHashRole: true);
            ScriptCollectionCodec<TValue> valueCodec =
                CreateReferenceAggregateCollectionRoleCodec(
                    valueEncode,
                    valueDecode,
                    isHashRole: false);
            SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(
                    value.Count);
                foreach ((TKey key, TValue itemValue) in value)
                {
                    if (key is null)
                        throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                    entries.Add(new SerializedReferenceDictionaryEntry<TValue>(
                        keyCodec.Encode(key),
                        itemValue));
                }
                entries.Sort(static (left, right) =>
                    left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
                for (int left = 0; left < entries.Count; left++)
                {
                    for (int right = left + 1; right < entries.Count; right++)
                    {
                        if (keyCodec.WireEquals(
                                entries[left].EncodedKey,
                                entries[right].EncodedKey))
                        {
                            throw new InvalidOperationException(
                                $"Dictionary field '{name}' contains duplicate serialized keys.");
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
                writer => WriteReferenceAggregateDictionary(
                    writer,
                    snapshot,
                    valueCodec));
        }

        public void StageHashSetValue<T>(
            uint fieldId,
            string name,
            byte elementTag,
            System.Collections.Generic.HashSet<T>? value)
            => StageHashSet(fieldId, name, elementTag, value, ScriptCollectionCodec<T>.CreateValue(elementTag));

        public void StageHashSetAssetRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value)
            => StageHashSet(
                fieldId,
                name,
                17,
                value,
                ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>));

        public void StageHashSetNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value)
            where T : Node
            => StageHashSet(
                fieldId,
                name,
                18,
                value,
                ScriptCollectionCodec<T>.CreateReference(
                    18,
                    ResolveNodeElement<T>,
                    ExtractNodeElement,
                    requireResolvedHashReferences: true));
    }
}
