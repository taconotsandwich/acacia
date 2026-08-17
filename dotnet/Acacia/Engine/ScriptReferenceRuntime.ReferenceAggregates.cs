using System.ComponentModel;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;
public static partial class ScriptReferenceRuntime
{

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T[]? ReadReferenceObjectReferenceAggregateArraySnapshot<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeArray(
                fieldId,
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static List<T>? ReadReferenceObjectReferenceAggregateListSnapshot<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeList(
                fieldId,
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static Dictionary<TKey, TValue>?
        ReadReferenceObjectReferenceAggregateDictionaryValueSnapshot<TKey, TValue>(
            IAcaciaReferenceObject source,
            uint fieldId,
            string fieldName,
            byte keyTag,
            Func<TKey, byte[]>? encodeKey,
            Func<byte[], TKey>? decodeKey,
            AcaciaReferenceValueEncoder<TValue> encodeValue,
            AcaciaReferenceAggregateDecoder<TValue> decodeValue)
        where TKey : notnull
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeDictionary(
                fieldId,
                fieldName,
                CreateCollectionRoleCodec(
                    keyTag,
                    encodeKey,
                    decodeKey,
                    isHashRole: true),
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeValue,
                    decodeValue,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static HashSet<T>?
        ReadReferenceObjectReferenceAggregateHashSetSnapshot<T>(
            IAcaciaReferenceObject source,
            uint fieldId,
            string fieldName,
            AcaciaReferenceValueEncoder<T> encodeElement,
            AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeSet(
                fieldId,
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        List<T>? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeList(
                fieldId,
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateDictionaryValue<TKey, TValue>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        Dictionary<TKey, TValue>? value,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        AcaciaReferenceValueEncoder<TValue> encodeValue,
        AcaciaReferenceAggregateDecoder<TValue> decodeValue)
        where TKey : notnull
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeDictionary(
                fieldId,
                fieldName,
                value,
                CreateCollectionRoleCodec(
                    keyTag,
                    encodeKey,
                    decodeKey,
                    isHashRole: true),
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeValue,
                    decodeValue,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        HashSet<T>? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeSet(
                fieldId,
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptList<T> CreateReferenceObjectListView<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        List<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateList(
            source,
            fieldId,
            fieldName,
            elementTag,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptList<T> CreateReferenceObjectReferenceAggregateListView<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        List<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateReferenceAggregateList(
            source,
            fieldId,
            fieldName,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptDictionary<TKey, TValue> CreateReferenceObjectDictionaryView<TKey, TValue>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte keyTag,
        byte valueTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        Func<TValue, byte[]>? encodeValue,
        Func<byte[], TValue>? decodeValue,
        Dictionary<TKey, TValue>? managedScratch)
        where TKey : notnull
        => ScriptReferenceCollectionViewRegistry.CreateDictionary(
            source,
            fieldId,
            fieldName,
            keyTag,
            valueTag,
            encodeKey,
            decodeKey,
            encodeValue,
            decodeValue,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptDictionary<TKey, TValue>
        CreateReferenceObjectReferenceAggregateDictionaryValueView<TKey, TValue>(
            IAcaciaReferenceObject source,
            uint fieldId,
            string fieldName,
            byte keyTag,
            Func<TKey, byte[]>? encodeKey,
            Func<byte[], TKey>? decodeKey,
            AcaciaReferenceValueEncoder<TValue> encodeValue,
            AcaciaReferenceAggregateDecoder<TValue> decodeValue,
            Dictionary<TKey, TValue>? managedScratch)
        where TKey : notnull
        => ScriptReferenceCollectionViewRegistry.CreateReferenceAggregateDictionaryValue(
            source,
            fieldId,
            fieldName,
            keyTag,
            encodeKey,
            decodeKey,
            encodeValue,
            decodeValue,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptHashSet<T> CreateReferenceObjectHashSetView<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        HashSet<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateHashSet(
            source,
            fieldId,
            fieldName,
            elementTag,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptHashSet<T> CreateReferenceObjectReferenceAggregateHashSetView<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        HashSet<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateReferenceAggregateHashSet(
            source,
            fieldId,
            fieldName,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectListView<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view,
        List<T>? value)
        => ScriptReferenceCollectionViewRegistry.WriteList(source, fieldName, view, value);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectDictionaryView<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view,
        Dictionary<TKey, TValue>? value)
        where TKey : notnull
        => ScriptReferenceCollectionViewRegistry.WriteDictionary(source, fieldName, view, value);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectHashSetView<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view,
        HashSet<T>? value)
        => ScriptReferenceCollectionViewRegistry.WriteHashSet(source, fieldName, view, value);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static List<T>? GetDetachedReferenceObjectList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view)
        => ScriptReferenceCollectionViewRegistry.GetDetachedList(source, fieldName, view);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static Dictionary<TKey, TValue>? GetDetachedReferenceObjectDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view)
        where TKey : notnull
        => ScriptReferenceCollectionViewRegistry.GetDetachedDictionary(source, fieldName, view);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static HashSet<T>? GetDetachedReferenceObjectHashSet<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view)
        => ScriptReferenceCollectionViewRegistry.GetDetachedHashSet(source, fieldName, view);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void ClearReferenceObjectCollectionScratch(IAcaciaReferenceObject source)
        => ScriptReferenceCollectionViewRegistry.ClearScratch(source);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScript.AggregateRootWriteBatch BeginReferenceObjectAggregateWrite(
        IAcaciaReferenceObject source)
    {
        ArgumentNullException.ThrowIfNull(source);
        RequireScriptThread();
        _ = RequireAttached(source);
        return new AcaciaScript.AggregateRootWriteBatch(source);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void CommitReferenceObjectAggregateWrite(
        IAcaciaReferenceObject source,
        AcaciaScript.AggregateRootWriteBatch batch)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(batch);
        RequireScriptThread();
        if (!batch.IsOwnedBy(source))
        {
            throw new InvalidOperationException(
                "A reference-object aggregate-root batch can only be committed by its owning object.");
        }
        ReferenceAttachment attachment = RequireAttached(source);
        _ = ScriptOwnerCache.For(ReferenceOwner(source, attachment))
            .PrepareReferenceOperationTarget();
        ScriptReferenceCapturedMutation mutation = batch.FinishReferenceMutation();
        _ = SubmitCapturedMutation(source, mutation);
    }
}
