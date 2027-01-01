using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine;

public abstract partial class AcaciaScript
{
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeDictionaryComponentRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull
        where TValue : Component =>
        WriteWholeDictionary(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeHashSetValue<T>(
        uint fieldId,
        string name,
        byte elementTag,
        System.Collections.Generic.HashSet<T>? value
    ) => WriteWholeHashSet(fieldId, name, value, ScriptCollectionCodec<T>.CreateValue(elementTag));

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeAggregateHashSet<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value,
        Func<T, byte[]> encode
    ) =>
        WriteWholeHashSet(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<T>.CreateAggregate(
                encode,
                _ => throw new InvalidOperationException("Whole-set aggregate encoding does not decode elements."),
                requireResolvedHashReferences: true
            )
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeHashSetAssetRefs<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value
    ) =>
        WriteWholeHashSet(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeHashSetNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.HashSet<T>? value)
        where T : Node =>
        WriteWholeHashSet(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveNodeElement<T>,
                ExtractNodeElement,
                requireResolvedHashReferences: true
            )
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeHashSetComponentRefs<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value
    )
        where T : Component =>
        WriteWholeHashSet(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveComponentElement<T>,
                ExtractComponentElement,
                requireResolvedHashReferences: true
            )
        );

    internal static ScriptCollectionCodec<T> CreateCollectionRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole
    )
    {
        if (tag == ArrayElementAggregateTag)
        {
            if (encode == null || decode == null)
                throw new InvalidOperationException(
                    "An aggregate dictionary role requires both generated codec delegates."
                );
            return ScriptCollectionCodec<T>.CreateAggregate(encode, decode, requireResolvedHashReferences: isHashRole);
        }

        if (encode != null || decode != null)
            throw new InvalidOperationException(
                $"Non-aggregate dictionary tag {tag} cannot carry aggregate codec delegates."
            );
        if (tag == ScriptFieldTagContract.AssetRef)
        {
            if (!typeof(T).IsGenericType || typeof(T).GetGenericTypeDefinition() != typeof(AssetRef<>))
            {
                throw new InvalidOperationException(
                    $"Dynamic dictionary tag {ScriptFieldTagContract.AssetRef} requires "
                        + $"AssetRef<T>, not {typeof(T).FullName}."
                );
            }
            return ScriptCollectionCodec<T>.CreateReference(
                ScriptFieldTagContract.AssetRef,
                GuidToAssetRef<T>,
                AssetRefToGuid<T>
            );
        }
        if (tag == ScriptFieldTagContract.WorldRef && typeof(Node).IsAssignableFrom(typeof(T)))
        {
            return ScriptCollectionCodec<T>.CreateReference(
                ScriptFieldTagContract.WorldRef,
                id =>
                    id == Guid.Empty ? default!
                    : World.TryGetNode(new NodeId(id), out Node? node) && node is T typed ? typed
                    : default!,
                value => value is Node { IsAlive: true } node ? node.NodeId.Value : Guid.Empty,
                requireResolvedHashReferences: isHashRole
            );
        }
        if (tag == ScriptFieldTagContract.WorldRef && typeof(Component).IsAssignableFrom(typeof(T)))
        {
            System.Reflection.MethodInfo resolveMethod = typeof(AcaciaScript)
                .GetMethod(
                    nameof(ResolveComponentElement),
                    System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static
                )!
                .MakeGenericMethod(typeof(T));
            var resolve = (Func<Guid, T>)resolveMethod.CreateDelegate(typeof(Func<Guid, T>));
            return ScriptCollectionCodec<T>.CreateReference(
                ScriptFieldTagContract.WorldRef,
                resolve,
                value => value is Component { IsAlive: true } component ? component.Node.NodeId.Value : Guid.Empty,
                requireResolvedHashReferences: isHashRole
            );
        }
        return ScriptCollectionCodec<T>.CreateValue(tag);
    }

    internal static ScriptCollectionCodec<T> CreateReferenceAggregateCollectionRoleCodec<T>(
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode,
        bool isHashRole
    ) => ScriptCollectionCodec<T>.CreateReferenceAggregate(encode, decode, requireResolvedHashReferences: isHashRole);

    private void WriteWholeDictionary<TKey, TValue>(
        uint fieldId,
        string name,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec
    )
        where TKey : notnull
    {
        RequireCollectionThread();
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        byte[] payload = EncodeDictionaryPayload(value, keyCodec, valueCodec);
        StoreDynamicFieldPayload(fieldId, payload);
    }

    private void WriteWholeHashSet<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value,
        ScriptCollectionCodec<T> codec
    )
    {
        RequireCollectionThread();
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        byte[] payload = EncodeHashSetPayload(value, codec);
        StoreDynamicFieldPayload(fieldId, payload);
    }

    internal static byte[] EncodeDictionaryPayload<TKey, TValue>(
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec
    )
        where TKey : notnull
    {
        if (value == null)
            return ScriptReferenceWireEncoding.NullPayload();

        var normalized = new System.Collections.Generic.Dictionary<TKey, TValue>(keyCodec.Comparer);
        foreach ((TKey key, TValue itemValue) in value)
        {
            if (key is null)
                throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
            normalized[key] = itemValue;
        }

        var entries = new (byte[] Key, byte[] Value)[normalized.Count];
        int length = 4;
        int index = 0;
        foreach ((TKey key, TValue itemValue) in normalized)
        {
            byte[] encodedKey = keyCodec.Encode(key);
            byte[] encodedValue = valueCodec.Encode(itemValue);
            entries[index++] = (encodedKey, encodedValue);
            length = checked(length + encodedKey.Length + encodedValue.Length);
        }

        byte[] payload = new byte[length];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, normalized.Count);
        int position = 4;
        foreach ((byte[] key, byte[] itemValue) in entries)
        {
            key.CopyTo(payload, position);
            position += key.Length;
            itemValue.CopyTo(payload, position);
            position += itemValue.Length;
        }
        return payload;
    }

    internal static byte[] EncodeHashSetPayload<T>(
        System.Collections.Generic.HashSet<T>? value,
        ScriptCollectionCodec<T> codec
    )
    {
        if (value == null)
            return ScriptReferenceWireEncoding.NullPayload();

        var normalized = new System.Collections.Generic.HashSet<T>(value, codec.Comparer);
        var elements = new byte[normalized.Count][];
        int length = 4;
        int index = 0;
        foreach (T element in normalized)
        {
            byte[] encoded = codec.Encode(element);
            elements[index++] = encoded;
            length = checked(length + encoded.Length);
        }

        byte[] payload = new byte[length];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, normalized.Count);
        int position = 4;
        foreach (byte[] element in elements)
        {
            element.CopyTo(payload, position);
            position += element.Length;
        }
        return payload;
    }

    internal void RequireCollectionThread()
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AggregateRootWriteBatch BeginAggregateRootWrite()
    {
        RequireCollectionThread();
        return new AggregateRootWriteBatch(this);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void CommitAggregateRootWrite(AggregateRootWriteBatch batch)
    {
        ArgumentNullException.ThrowIfNull(batch);
        RequireCollectionThread();
        if (!batch.IsOwnedBy(this))
            throw new InvalidOperationException(
                "An aggregate-root batch can only be committed by its owning script instance."
            );

        if (batch.RequiresReferenceMutation)
        {
            _ = OwnerCache.PrepareReferenceOperationTarget();
            ScriptReferenceCapturedMutation mutation = batch.FinishReferenceMutation();
            _ = ScriptReferenceRuntime.SubmitCapturedMutation(this, mutation);
            return;
        }

        OwnerCache.WriteBatch(batch.FinishPacketWrites());
    }
}
