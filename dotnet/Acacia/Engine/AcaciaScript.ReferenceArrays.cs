using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine;

public abstract partial class AcaciaScript
{
    /// <summary>Decode the length-prefixed string wire format; a <c>-1</c> prefix is null.</summary>
    private static string? DecodeStringPayload(byte[] payload)
    {
        if (payload.Length < 4)
            return null;

        int length = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (length < 0)
            return null;
        if (length > payload.Length - 4)
            length = payload.Length - 4;
        return System.Text.Encoding.UTF8.GetString(payload, 4, length);
    }

    // -----------------------------------------------------------------
    // Woven reference-element array/list accessors (Tier-4 ref elements)
    //
    // A collection element typed AssetRef<T>, Node, or a Component subclass is
    // stored as a 16-byte RFC-4122 big-endian GUID element -- the same slot shape
    // a fixed reference field uses -- so the native array/list codec (which treats
    // element tags 17/18 as fixed 16-byte elements) needs no change. These helpers
    // marshal one element between that stored GUID and the live object exactly like
    // the fixed ref-field accessors: an AssetRef is pure value construction, a Node
    // is one id->node lookup, a Component is an id->node lookup then a typed
    // component fetch, and a write stores the target's stable id (Guid.Empty for a
    // null or no-longer-alive target). The array forwarders call the typed helpers
    // (protected, emitted onto game-assembly subclasses); the list shim calls the
    // raw-GUID entry points (internal, the shim lives in this assembly).
    // -----------------------------------------------------------------

    /// <summary>Asset-reference element tag (a 16-byte GUID element).</summary>
    private const byte ArrayElementAssetRefTag = ScriptFieldTagContract.AssetRef;

    /// <summary>Node/Component reference element tag (a 16-byte GUID element).</summary>
    private const byte ArrayElementNodeRefTag = ScriptFieldTagContract.WorldRef;

    /// <summary>Read one 16-byte GUID element out of native storage (RFC-4122 big-endian).</summary>
    private Guid ReadArrayElementGuid(uint fieldId, string name, int index, byte tag)
    {
        Span<byte> buffer = stackalloc byte[16];
        GetArrayElement(fieldId, name, index, tag, buffer);
        return UuidConvert.FromBigEndian(buffer);
    }

    /// <summary>Overwrite one 16-byte GUID element in native storage, restamping the field.</summary>
    private void WriteArrayElementGuid(uint fieldId, string name, int index, byte tag, Guid value)
    {
        Span<byte> buffer = stackalloc byte[16];
        UuidConvert.ToBigEndian(value, buffer);
        SetArrayElement(fieldId, name, index, tag, buffer);
    }

    /// <summary>
    /// Read one <see cref="AssetRef{T}"/> element; an all-zero slot is <see cref="AssetRef{T}.Empty"/>.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AssetRef<T> ReadArrayElementAssetRef<T>(uint fieldId, string name, int index)
        where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(fieldId, name, index, ArrayElementAssetRefTag);
        return id == Guid.Empty ? AssetRef<T>.Empty : AssetRef<T>.From(id);
    }

    /// <summary>Overwrite one <see cref="AssetRef{T}"/> element, restamping the field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayElementAssetRef<T>(uint fieldId, string name, int index, AssetRef<T> value)
        where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(fieldId, name, index, ArrayElementAssetRefTag, value.Id.Value);
    }

    /// <summary>Read one node-reference element, resolving the live node; empty/dead/mismatch is <c>null</c>.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T? ReadArrayElementNode<T>(uint fieldId, string name, int index)
        where T : Node
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(fieldId, name, index, ArrayElementNodeRefTag);
        if (id == Guid.Empty)
            return null;
        return World.TryGetNode(new NodeId(id), out Node? node) ? node as T : null;
    }

    /// <summary>Overwrite one node-reference element, storing the node's id (empty for null/dead).</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayElementNodeRef(uint fieldId, string name, int index, Node? node)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(
            fieldId,
            name,
            index,
            ArrayElementNodeRefTag,
            node is { IsAlive: true } ? node.NodeId.Value : Guid.Empty
        );
    }

    /// <summary>Read one component-reference element via the owning node; empty/dead/missing is <c>null</c>.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T? ReadArrayElementComponent<T>(uint fieldId, string name, int index)
        where T : Component
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(fieldId, name, index, ArrayElementNodeRefTag);
        if (id == Guid.Empty)
            return null;
        if (World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet<T>(out T? component))
            return component;
        return null;
    }

    /// <summary>
    /// Overwrite one component-reference element, storing the OWNING node's id (empty for null/dead).
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayElementComponentRef(uint fieldId, string name, int index, Component? component)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(
            fieldId,
            name,
            index,
            ArrayElementNodeRefTag,
            component is { IsAlive: true } ? component.Node.NodeId.Value : Guid.Empty
        );
    }

    /// <summary>Replace a whole <see cref="AssetRef{T}"/> array field, restamping the field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayAssetRefValue<T>(uint fieldId, string name, AssetRef<T>[]? value)
        where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i].Id.Value;
        }

        StoreDynamicFieldPayload(fieldId, EncodeGuidArrayPayload(guids));
    }

    /// <summary>Replace a whole node-reference array field, restamping the field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayNodeRefValue(uint fieldId, string name, Node[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i] is { IsAlive: true } node ? node.NodeId.Value : Guid.Empty;
        }

        StoreDynamicFieldPayload(fieldId, EncodeGuidArrayPayload(guids));
    }

    /// <summary>Replace a whole component-reference array field, restamping the field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayComponentRefValue(uint fieldId, string name, Component[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i] is { IsAlive: true } component ? component.Node.NodeId.Value : Guid.Empty;
        }

        StoreDynamicFieldPayload(fieldId, EncodeGuidArrayPayload(guids));
    }

    /// <summary>
    /// Encode the fixed-width reference-collection wire format: a little-endian
    /// <c>Int32</c> element count (<c>-1</c> for a null collection) followed by each
    /// element's 16 RFC-4122 big-endian GUID bytes. Shared by the whole-array/whole-
    /// list reference writers and the list shim's bulk replace.
    /// </summary>
    internal static byte[] EncodeGuidArrayPayload(Guid[]? guids)
    {
        if (guids == null)
            return ScriptReferenceWireEncoding.NullPayload();

        byte[] payload = new byte[4 + (16 * guids.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, guids.Length);
        for (int i = 0; i < guids.Length; i++)
            UuidConvert.ToBigEndian(guids[i], payload.AsSpan(4 + (16 * i)));

        return payload;
    }

    /// <summary>The list field's native change stamp, polled by an enumerator for invalidation.</summary>
    internal ulong ListVersion(uint fieldId, string name) => FetchDynamicFieldVersion(fieldId);

    /// <summary>
    /// Bind (and return) the live <see cref="AcaciaScriptList{T}"/> view over a woven
    /// <c>List&lt;T&gt;</c> field. Called only by weaver-generated per-field shim
    /// getters, which cache the result on the instance and bake the field name,
    /// element tag, and string-vs-value discriminant as constants. A fresh managed
    /// instance (after an ALC hot-reload, or a clone) starts with a null cache and
    /// re-binds lazily, so the shim never outlives the instance it is bound to.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateListShim<T>(uint fieldId, string name, byte elementTag, bool isStringElement) =>
        new AcaciaScriptList<T>(this, fieldId, name, elementTag, isStringElement);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateAggregateListShim<T>(
        uint fieldId,
        string name,
        Func<T, byte[]> encode,
        Func<byte[], T> decode
    ) => new(this, fieldId, name, ScriptCollectionCodec<T>.CreateAggregate(encode, decode));

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptList<T> CreateSerializedReferenceListShim<T>(uint fieldId, string name)
        where T : class =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            ScriptCollectionCodec<T>.CreateReferenceRid()
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeSerializedReferenceList<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.List<T>? value
    )
        where T : class =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeList(fieldId, name, value, ScriptCollectionCodec<T>.CreateReferenceRid());

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T? ReadSerializedReferenceArrayElement<T>(uint fieldId, string name, int index)
        where T : class
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        return ScriptReferenceCollectionStorageBackend.For(this).ReadReferenceArrayElement<T>(fieldId, name, index);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteSerializedReferenceArrayElement<T>(uint fieldId, string name, int index, T? value)
        where T : class =>
        ScriptReferenceCollectionStorageBackend.For(this).WriteReferenceArrayElement(fieldId, name, index, value);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeSerializedReferenceArray<T>(uint fieldId, string name, T[]? value)
        where T : class =>
        ScriptReferenceCollectionStorageBackend.For(this).ReplaceWholeReferenceArray(fieldId, name, value);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptDictionary<TKey, TValue> CreateSerializedReferenceDictionaryValueShim<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey
    )
        where TKey : notnull
        where TValue : class =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            CreateCollectionRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true),
            ScriptCollectionCodec<TValue>.CreateReferenceRid()
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeSerializedReferenceDictionary<TKey, TValue>(
        uint fieldId,
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        System.Collections.Generic.Dictionary<TKey, TValue>? value
    )
        where TKey : notnull
        where TValue : class =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeDictionary(
                fieldId,
                name,
                value,
                CreateCollectionRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true),
                ScriptCollectionCodec<TValue>.CreateReferenceRid()
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected AcaciaScriptHashSet<T> CreateSerializedReferenceHashSetShim<T>(uint fieldId, string name)
        where T : class =>
        new(
            ScriptReferenceCollectionStorageBackend.For(this),
            fieldId,
            name,
            ScriptCollectionCodec<T>.CreateReferenceRid()
        );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeSerializedReferenceHashSet<T>(
        uint fieldId,
        string name,
        System.Collections.Generic.HashSet<T>? value
    )
        where T : class =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeSet(fieldId, name, value, ScriptCollectionCodec<T>.CreateReferenceRid());

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected int ReadReferenceAggregateArrayLength<T>(
        uint fieldId,
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReadArrayLength(
                fieldId,
                name,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T ReadReferenceAggregateArrayElement<T>(
        uint fieldId,
        string name,
        int index,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReadArrayElement(
                fieldId,
                name,
                index,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteReferenceAggregateArrayElement<T>(
        uint fieldId,
        string name,
        int index,
        T value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .WriteArrayElement(
                fieldId,
                name,
                index,
                value,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
            );

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeReferenceAggregateArray<T>(
        uint fieldId,
        string name,
        T[]? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode
    ) =>
        ScriptReferenceCollectionStorageBackend
            .For(this)
            .ReplaceWholeArray(
                fieldId,
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(encode, decode, isHashRole: false)
            );
}
