using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public abstract partial class AcaciaScript
{
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateReferenceAggregateListShim<T>(
        uint fieldId,
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeReferenceAggregateList<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.List<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeList(
                fieldId,
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateReferenceAggregateDictionaryValueShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        AcaciaReferenceValueEncoder<TValue> encodeValue,
        AcaciaReferenceAggregateDecoder<TValue> decodeValue
    )
        where TKey : notnull =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            CreateCollectionRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true),
            CreateReferenceAggregateCollectionRoleCodec(encodeValue, decodeValue, isHashRole: false)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeReferenceAggregateDictionary<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        AcaciaReferenceValueEncoder<TValue> encodeValue,
        AcaciaReferenceAggregateDecoder<TValue> decodeValue
    )
        where TKey : notnull =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeDictionary(
                fieldId,
                name,
                value,
                CreateCollectionRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true),
                CreateReferenceAggregateCollectionRoleCodec(encodeValue, decodeValue, isHashRole: false)
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateReferenceAggregateHashSetShim<T>(
        uint fieldId,
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: true)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeReferenceAggregateHashSet<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeSet(
                fieldId,
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: true)
            );

    /// <summary>Bind a live view over a woven <c>List&lt;AssetRef&lt;T&gt;&gt;</c> field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateAssetRefListShim<T>(uint fieldId, string name) =>
        new AcaciaScriptList<T>(this, fieldId, name, ArrayElementAssetRefTag, GuidToAssetRef<T>, AssetRefToGuid<T>);

    /// <summary>Bind a live view over a woven <c>List&lt;T&gt;</c> field of node references.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateNodeRefListShim<T>(uint fieldId, string name)
        where T : Node =>
        new AcaciaScriptList<T>(this, fieldId, name, ArrayElementNodeRefTag, ResolveNodeElement<T>, ExtractNodeElement);

    /// <summary>Bind a live view over a woven <c>List&lt;T&gt;</c> field of component references.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateComponentRefListShim<T>(uint fieldId, string name)
        where T : Component =>
        new AcaciaScriptList<T>(
            this,
            fieldId,
            name,
            ArrayElementNodeRefTag,
            ResolveComponentElement<T>,
            ExtractComponentElement
        );

    /// <summary>
    /// Reinterpret a stored GUID as an <see cref="AssetRef{T}"/> (layout-identical to <see cref="Guid"/>).
    /// </summary>
    internal static T GuidToAssetRef<T>(Guid id) => Unsafe.As<Guid, T>(ref id);

    /// <summary>Reinterpret an <see cref="AssetRef{T}"/> element as its stored GUID.</summary>
    internal static Guid AssetRefToGuid<T>(T value) => Unsafe.As<T, Guid>(ref value);

    /// <summary>Resolve a node-reference list element; empty/dead/mismatch is <c>null</c>.</summary>
    internal static T ResolveNodeElement<T>(Guid id)
        where T : Node
    {
        if (id == Guid.Empty)
            return null!;
        return World.TryGetNode(new NodeId(id), out Node? node) ? (node as T)! : null!;
    }

    /// <summary>Extract a node-reference list element's stored id (empty for null/dead).</summary>
    internal static Guid ExtractNodeElement<T>(T value)
        where T : Node => value is { IsAlive: true } node ? node.NodeId.Value : Guid.Empty;

    /// <summary>
    /// Resolve a component-reference list element via the owning node; empty/dead/missing is <c>null</c>.
    /// </summary>
    internal static T ResolveComponentElement<T>(Guid id)
        where T : Component
    {
        if (id == Guid.Empty)
            return null!;
        return World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet<T>(out T? component)
            ? component!
            : null!;
    }

    /// <summary>Extract a component-reference list element's OWNING node id (empty for null/dead).</summary>
    internal static Guid ExtractComponentElement<T>(T value)
        where T : Component => value is { IsAlive: true } component ? component.Node.NodeId.Value : Guid.Empty;

    /// <summary>Replace a woven <c>List&lt;AssetRef&lt;T&gt;&gt;</c> field from a whole-list assignment.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeListAssetRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeGuidListPayload(value, AssetRefToGuid<T>));
    }

    /// <summary>Replace a woven node-reference list field from a whole-list assignment.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeListNodeRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
        where T : Node
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeGuidListPayload(value, ExtractNodeElement));
    }

    /// <summary>Replace a woven component-reference list field from a whole-list assignment.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeListComponentRefs<T>(uint fieldId, string name, System.Collections.Generic.List<T>? value)
        where T : Component
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeGuidListPayload(value, ExtractComponentElement));
    }

    /// <summary>
    /// Encode a whole reference list to the shared GUID-collection wire format (<c>null</c> list is <c>-1</c>).
    /// </summary>
    internal static byte[] EncodeGuidListPayload<T>(System.Collections.Generic.List<T>? value, Func<T, Guid> extract)
    {
        if (value == null)
            return EncodeGuidArrayPayload(null);

        Guid[] guids = new Guid[value.Count];
        for (int i = 0; i < value.Count; i++)
            guids[i] = extract(value[i]);
        return EncodeGuidArrayPayload(guids);
    }

    /// <summary>
    /// Replace a woven value-element list's entire payload from a whole-list
    /// assignment (<c>field = new List&lt;T&gt;{ ... }</c>, <c>field = null</c>),
    /// restamping the field. The weaver-emitted set-all forwarder passes the
    /// assigned <see cref="System.Collections.Generic.List{T}"/> straight through.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeListValue<T>(
        uint fieldId,
        string name,
        byte tag,
        System.Collections.Generic.List<T>? value
    )
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeValuePayloadUnconstrained(value?.ToArray()));
    }

    /// <summary>Replace a woven string-element list's entire payload from a whole-list assignment.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeListStrings(uint fieldId, string name, System.Collections.Generic.List<string>? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeStringArrayPayload(value?.ToArray()));
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeAggregateList<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.List<T>? value,
        Func<T, byte[]> encode
    )
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
        StoreDynamicFieldPayload(fieldId, EncodeAggregateSequence(value, encode));
    }

    /// <summary>
    /// Encode the fixed-width array/list wire format without an <c>unmanaged</c>
    /// constraint (the constrained <see cref="EncodeArrayValuePayload{T}"/>'s twin,
    /// for the shim's unconstrained element type). A <c>null</c> array encodes as a
    /// <c>-1</c> null-collection count.
    /// </summary>
    internal static byte[] EncodeValuePayloadUnconstrained<T>(T[]? value)
    {
        if (value == null)
            return ScriptReferenceWireEncoding.NullPayload();

        int size = Unsafe.SizeOf<T>();
        byte[] payload = new byte[4 + (size * value.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, value.Length);
        Span<byte> cursor = payload.AsSpan(4);
        for (int i = 0; i < value.Length; i++)
        {
            Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(cursor), value[i]);
            cursor = cursor.Slice(size);
        }

        return payload;
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateDictionaryShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag
    )
        where TKey : notnull =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateValue(valueTag)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateAggregateDictionaryShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode,
        Func<TValue, byte[]>? valueEncode,
        Func<byte[], TValue>? valueDecode
    )
        where TKey : notnull =>
        new(
            this,
            fieldId,
            name,
            CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
            CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateAssetRefDictionaryShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag
    )
        where TKey : notnull =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateNodeRefDictionaryShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag
    )
        where TKey : notnull
        where TValue : Node =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateComponentRefDictionaryShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag
    )
        where TKey : notnull
        where TValue : Component =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateHashSetShim<T>(uint fieldId, string name, byte elementTag) =>
        new(this, fieldId, name, ScriptCollectionCodec<T>.CreateValue(elementTag));

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateAggregateHashSetShim<T>(
        uint fieldId,
        string name,
        Func<T, byte[]> encode,
        Func<byte[], T> decode
    ) =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<T>.CreateAggregate(encode, decode, requireResolvedHashReferences: true)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateAssetRefHashSetShim<T>(uint fieldId, string name) =>
        new(this, fieldId, name, ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>));

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateNodeRefHashSetShim<T>(uint fieldId, string name)
        where T : Node =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveNodeElement<T>,
                ExtractNodeElement,
                requireResolvedHashReferences: true
            )
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateComponentRefHashSetShim<T>(uint fieldId, string name)
        where T : Component =>
        new(
            this,
            fieldId,
            name,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveComponentElement<T>,
                ExtractComponentElement,
                requireResolvedHashReferences: true
            )
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeDictionaryValue<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull =>
        WriteWholeDictionary(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateValue(valueTag)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeAggregateDictionary<TKey, TValue>(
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
        WriteWholeDictionary(
            fieldId,
            name,
            value,
            CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
            CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeDictionaryAssetRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull =>
        WriteWholeDictionary(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>)
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeDictionaryNodeRefs<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull
        where TValue : Node =>
        WriteWholeDictionary(
            fieldId,
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement)
        );
}
