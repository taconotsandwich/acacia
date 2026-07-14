using System.ComponentModel;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceFactoryStatus : byte
{
    MissingFactory = 0,
    Created = 1,
}

[EditorBrowsable(EditorBrowsableState.Never)]
public readonly struct ReferenceFactoryResult
{
    public ReferenceFactoryStatus Status { get; }
    public IAcaciaReferenceObject? Reference { get; }
    public bool Found => Status == ReferenceFactoryStatus.Created;

    private ReferenceFactoryResult(
        ReferenceFactoryStatus status,
        IAcaciaReferenceObject? reference)
    {
        Status = status;
        Reference = reference;
    }

    internal static ReferenceFactoryResult Created(IAcaciaReferenceObject reference) =>
        new(ReferenceFactoryStatus.Created, reference);

    internal static ReferenceFactoryResult Missing() =>
        new(ReferenceFactoryStatus.MissingFactory, null);
}

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceFieldRole : byte
{
    Fixed = 0,
    DynamicElement = 1,
    DynamicValue = 2,
}

[EditorBrowsable(EditorBrowsableState.Never)]
public static class ScriptReferenceRuntime
{
    private const byte FixedTagF32 = 0;
    private const byte FixedTagI32 = 1;
    private const byte FixedTagBool = 2;
    private const byte FixedTagF64 = 3;
    private const byte FixedTagI64 = 4;
    private const byte FixedTagI16 = 5;
    private const byte FixedTagU32 = 6;
    private const byte FixedTagU64 = 7;
    private const byte FixedTagVector2 = 8;
    private const byte FixedTagVector3 = 9;
    private const byte FixedTagVector4 = 10;
    private const byte FixedTagQuaternion = 11;
    private const byte FixedTagU8 = 12;
    private const byte FixedTagI8 = 14;
    private const byte FixedTagU16 = 15;
    private const byte FixedTagChar = 16;
    private const byte FixedTagAssetReference = 17;
    private const byte FixedTagNodeReference = 18;
    private const byte FixedTagReferenceRid = 20;

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static string? ReadReferenceObjectDynamicString(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName)
        => ScriptReferenceCollectionStorageBackend.For(source).ReadDynamicValue(
            fieldId,
            fieldName,
            ScriptCollectionCodec<string>.CreateValue(13));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectDynamicString(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        string? value)
        => ScriptReferenceCollectionStorageBackend.For(source).WriteDynamicValue(
            fieldId,
            fieldName,
            value!,
            ScriptCollectionCodec<string>.CreateValue(13));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static int ReadReferenceObjectArrayLength<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayLength(
                fieldId,
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T ReadReferenceObjectArrayElement<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        int index,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayElement(
                fieldId,
                fieldName,
                index,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectArrayElement<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        int index,
        T value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .WriteArrayElement(
                fieldId,
                fieldName,
                index,
                value,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectArray<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        T[]? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeArray(
                fieldId,
                fieldName,
                value,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T[]? ReadReferenceObjectArraySnapshot<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeArray(
                fieldId,
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static List<T>? ReadReferenceObjectListSnapshot<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeList(
                fieldId,
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static Dictionary<TKey, TValue>?
        ReadReferenceObjectDictionarySnapshot<TKey, TValue>(
            IAcaciaReferenceObject source,
            uint fieldId,
            string fieldName,
            byte keyTag,
            byte valueTag,
            Func<TKey, byte[]>? encodeKey,
            Func<byte[], TKey>? decodeKey,
            Func<TValue, byte[]>? encodeValue,
            Func<byte[], TValue>? decodeValue)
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
                CreateCollectionRoleCodec(
                    valueTag,
                    encodeValue,
                    decodeValue,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static HashSet<T>? ReadReferenceObjectHashSetSnapshot<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeSet(
                fieldId,
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        List<T>? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeList(
                fieldId,
                fieldName,
                value,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        Dictionary<TKey, TValue>? value,
        byte keyTag,
        byte valueTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        Func<TValue, byte[]>? encodeValue,
        Func<byte[], TValue>? decodeValue)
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
                CreateCollectionRoleCodec(
                    valueTag,
                    encodeValue,
                    decodeValue,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        HashSet<T>? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeSet(
                fieldId,
                fieldName,
                value,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static int ReadReferenceObjectReferenceAggregateArrayLength<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayLength(
                fieldId,
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T ReadReferenceObjectReferenceAggregateArrayElement<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        int index,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayElement(
                fieldId,
                fieldName,
                index,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectReferenceAggregateArrayElement<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        int index,
        T value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .WriteArrayElement(
                fieldId,
                fieldName,
                index,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateArray<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        T[]? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeArray(
                fieldId,
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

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

    private static ScriptCollectionCodec<T> CreateCollectionRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole)
        => tag == FixedTagReferenceRid
            ? encode is null && decode is null
                ? ScriptCollectionCodec<T>.CreateReferenceRid()
                : throw new InvalidOperationException(
                    "A direct RID collection role cannot carry aggregate codec delegates.")
            : AcaciaScript.CreateCollectionRoleCodec(tag, encode, decode, isHashRole);
    private sealed class FactoryEntry
    {
        internal ulong TypeId { get; }
        internal ulong LayoutFingerprint { get; }
        internal string CanonicalTypeName { get; }
        internal Func<object> Factory { get; }

        internal FactoryEntry(
            ulong typeId,
            ulong layoutFingerprint,
            string canonicalTypeName,
            Func<object> factory)
        {
            TypeId = typeId;
            LayoutFingerprint = layoutFingerprint;
            CanonicalTypeName = canonicalTypeName;
            Factory = factory;
        }
    }

    private static readonly object Gate = new();
    private static readonly Dictionary<ulong, FactoryEntry> FactoriesById = new();
    private static readonly Dictionary<string, FactoryEntry> FactoriesByName =
        new(StringComparer.Ordinal);
    private static readonly HashSet<(ulong TypeId, string CanonicalTypeName)> MissingFactoryWarnings =
        new();
    private static Action<string> WarningSink = static message =>
        Debug.LogWarningAlways(message, "ScriptReference");

    public static void RegisterFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string canonicalTypeName,
        Func<object> factory)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId), "A reference factory needs a non-zero canonical type ID.");
        if (layoutFingerprint == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutFingerprint), "A reference factory needs a non-zero woven layout fingerprint.");
        ArgumentException.ThrowIfNullOrWhiteSpace(canonicalTypeName);
        ArgumentNullException.ThrowIfNull(factory);

        lock (Gate)
        {
            bool hasId = FactoriesById.TryGetValue(typeId, out FactoryEntry? byId);
            bool hasName = FactoriesByName.TryGetValue(canonicalTypeName, out FactoryEntry? byName);
            if (!hasId && !hasName)
            {
                var entry = new FactoryEntry(
                    typeId,
                    layoutFingerprint,
                    canonicalTypeName,
                    factory);
                FactoriesById.Add(typeId, entry);
                FactoriesByName.Add(canonicalTypeName, entry);
                return;
            }

            if (!hasId || !hasName || !ReferenceEquals(byId, byName))
            {
                throw new InvalidOperationException(
                    $"Reference factory registration conflicts for type ID 0x{typeId:X16} and canonical name '{canonicalTypeName}'.");
            }
            if (byId!.TypeId != typeId ||
                byId.LayoutFingerprint != layoutFingerprint ||
                !string.Equals(byId.CanonicalTypeName, canonicalTypeName, StringComparison.Ordinal) ||
                !byId.Factory.Equals(factory))
            {
                throw new InvalidOperationException(
                    $"Reference factory registration for type ID 0x{typeId:X16} and canonical name '{canonicalTypeName}' is not an exact duplicate.");
            }
        }
    }

    public static ReferenceFactoryResult Create(
        ulong typeId,
        string canonicalTypeName)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId), "A reference lookup needs a non-zero canonical type ID.");
        ArgumentException.ThrowIfNullOrWhiteSpace(canonicalTypeName);

        FactoryEntry? entry;
        lock (Gate)
        {
            bool hasId = FactoriesById.TryGetValue(typeId, out FactoryEntry? byId);
            bool hasName = FactoriesByName.TryGetValue(canonicalTypeName, out FactoryEntry? byName);
            if (!hasId && !hasName)
                return ReferenceFactoryResult.Missing();
            if (!hasId || !hasName || !ReferenceEquals(byId, byName))
            {
                throw new InvalidOperationException(
                    $"Reference factory lookup did not exactly match type ID 0x{typeId:X16} and canonical name '{canonicalTypeName}'.");
            }
            entry = byId;
        }

        object? created = entry!.Factory();
        if (created is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                $"Reference factory for '{entry.CanonicalTypeName}' (0x{entry.TypeId:X16}) returned an object that does not implement {nameof(IAcaciaReferenceObject)}.");
        }
        if (reference.AcaciaReferenceTypeId != entry.TypeId ||
            reference.AcaciaReferenceLayoutId != entry.LayoutFingerprint)
        {
            throw new InvalidOperationException(
                $"Reference factory for '{entry.CanonicalTypeName}' returned woven identity " +
                $"0x{reference.AcaciaReferenceTypeId:X16}/0x{reference.AcaciaReferenceLayoutId:X16}, " +
                $"but registration requires 0x{entry.TypeId:X16}/0x{entry.LayoutFingerprint:X16}.");
        }
        return ReferenceFactoryResult.Created(reference);
    }

    public static T? ReadReferenceField<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        string storageName)
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment))
            .PrepareReferenceOperationTarget();
        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            cache.ReadFixedBytes(fieldId, offset, sizeof(ulong)).Span);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
            throw new InvalidDataException($"Fixed field '{storageName}' contains invalid RID {referenceId}.");
        if (!cache.TryGetResolvedReference(
                fieldId,
                ScriptResolvedReferenceRole.Fixed,
                checked((uint)offset),
                out ScriptResolvedReferenceValue? resolvedValue,
                out ScriptOwnerCache resolvedCache))
        {
            if (referenceId == 0)
                return null;
            throw new InvalidDataException(
                $"FETCH omitted resolved-reference metadata for fixed field '{storageName}'.");
        }
        IAcaciaReferenceObject? resolved = ScriptReferenceHandleRegistry.Resolve(
            resolvedCache,
            resolvedValue!,
            Create);
        if (resolved is null)
            return null;
        if (resolved is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned a managed object incompatible with serialized field '{storageName}'.");
    }

    public static void WriteReferenceField<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        string storageName,
        T? value)
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment))
            .PrepareReferenceOperationTarget();
        ulong expectedPreviousReferenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            cache.ReadFixedBytes(fieldId, offset, sizeof(ulong)).Span);
        var writer = new ScriptReferenceMutationWriter(
            attachment.EntityBits,
            attachment.TableOwnerId);
        writer.AddReferencePatch(
            fieldId,
            storageName,
            offset,
            expectedPreviousReferenceId,
            value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    private static ScriptOwnerKey ReferenceOwner(
        IAcaciaReferenceObject source,
        ReferenceAttachment attachment)
    {
        if (source.AcaciaReferenceTypeId != attachment.TypeId ||
            source.AcaciaReferenceLayoutId != attachment.LayoutId)
        {
            throw new InvalidOperationException(
                "Reference object woven identity does not match its attachment.");
        }
        return new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            attachment.EntityBits,
            attachment.TypeId,
            attachment.LayoutId,
            attachment.TableOwnerId,
            attachment.ReferenceId);
    }

    internal static void WriteScriptReferenceField(
        AcaciaScript source,
        uint fieldId,
        int offset,
        string storageName,
        ulong expectedPreviousReferenceId,
        object? value)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId: 0);
        writer.AddReferencePatch(
            fieldId,
            storageName,
            offset,
            expectedPreviousReferenceId,
            value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    internal static ulong SubmitCapturedMutation(
        IAcaciaReferenceObject source,
        ScriptReferenceCapturedMutation mutation)
    {
        ArgumentNullException.ThrowIfNull(source);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerKey owner = ReferenceOwner(source, attachment);
        RequireExactSourceAttachment(source, attachment);
        ulong tableOwnerId = ScriptReferenceTransaction.Execute(owner, mutation);
        RequireExactSourceAttachment(source, attachment);
        return tableOwnerId;
    }

    internal static ulong SubmitCapturedMutation(
        AcaciaScript source,
        ScriptReferenceCapturedMutation mutation)
    {
        ArgumentNullException.ThrowIfNull(source);
        RequireScriptThread();
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        ScriptOwnerKey owner = source.PacketOwnerKey;
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        ulong tableOwnerId = ScriptReferenceTransaction.Execute(owner, mutation);
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        return tableOwnerId;
    }

    internal static byte[] ReadScriptMutationFieldBytes(
        AcaciaScript source,
        uint fieldId,
        string fieldName)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        if (entityBits == 0)
            throw new InvalidOperationException("A script mutation-field read requires an attached entity.");
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        byte[] bytes = source.OwnerCache.DynamicField(fieldId).Bytes.ToArray();
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        return bytes;
    }

    public static T ReadFixedValue<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ValidateFixedValueType<T>(serializedTypeTag);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        T value = cache.ReadFixed<T>(fieldId, offset, Unsafe.SizeOf<T>());
        RequireExactSourceAttachment(source, attachment);
        return value;
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static object ReadFixedValueBoxed(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        byte serializedTypeTag,
        Type managedType)
    {
        ArgumentNullException.ThrowIfNull(managedType);
        object value = serializedTypeTag switch
        {
            FixedTagF32 => ReadFixedValue<float>(source, fieldId, offset, serializedTypeTag),
            FixedTagI32 => ReadFixedValue<int>(source, fieldId, offset, serializedTypeTag),
            FixedTagBool => ReadFixedValue<bool>(source, fieldId, offset, serializedTypeTag),
            FixedTagF64 => ReadFixedValue<double>(source, fieldId, offset, serializedTypeTag),
            FixedTagI64 => ReadFixedValue<long>(source, fieldId, offset, serializedTypeTag),
            FixedTagI16 => ReadFixedValue<short>(source, fieldId, offset, serializedTypeTag),
            FixedTagU32 => ReadFixedValue<uint>(source, fieldId, offset, serializedTypeTag),
            FixedTagU64 => ReadFixedValue<ulong>(source, fieldId, offset, serializedTypeTag),
            FixedTagVector2 => ReadFixedValue<System.Numerics.Vector2>(
                source, fieldId, offset, serializedTypeTag),
            FixedTagVector3 => ReadFixedValue<System.Numerics.Vector3>(
                source, fieldId, offset, serializedTypeTag),
            FixedTagVector4 => ReadFixedValue<System.Numerics.Vector4>(
                source, fieldId, offset, serializedTypeTag),
            FixedTagQuaternion => ReadFixedValue<System.Numerics.Quaternion>(
                source, fieldId, offset, serializedTypeTag),
            FixedTagU8 => ReadFixedValue<byte>(source, fieldId, offset, serializedTypeTag),
            FixedTagI8 => ReadFixedValue<sbyte>(source, fieldId, offset, serializedTypeTag),
            FixedTagU16 => ReadFixedValue<ushort>(source, fieldId, offset, serializedTypeTag),
            FixedTagChar => ReadFixedValue<char>(source, fieldId, offset, serializedTypeTag),
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} cannot be read through boxed fixed storage."),
        };
        return managedType.IsEnum ? Enum.ToObject(managedType, value) : value;
    }

    private static T ReadFixedRaw<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        T value = cache.ReadFixed<T>(fieldId, offset, Unsafe.SizeOf<T>());
        RequireExactSourceAttachment(source, attachment);
        return value;
    }

    public static void WriteFixedValue<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        T value,
        byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ValidateFixedValueType<T>(serializedTypeTag);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        cache.WriteFixed(fieldId, offset, Unsafe.SizeOf<T>(), value);
        RequireExactSourceAttachment(source, attachment);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteFixedValueBoxed(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        object? value,
        byte serializedTypeTag,
        Type managedType)
    {
        ArgumentNullException.ThrowIfNull(value);
        ArgumentNullException.ThrowIfNull(managedType);
        object normalized = managedType.IsEnum
            ? Convert.ChangeType(value, Enum.GetUnderlyingType(managedType))
            : value;
        switch (serializedTypeTag)
        {
            case FixedTagF32:
                WriteFixedValue(source, fieldId, offset, (float)normalized, serializedTypeTag);
                break;
            case FixedTagI32:
                WriteFixedValue(source, fieldId, offset, (int)normalized, serializedTypeTag);
                break;
            case FixedTagBool:
                WriteFixedValue(source, fieldId, offset, (bool)normalized, serializedTypeTag);
                break;
            case FixedTagF64:
                WriteFixedValue(source, fieldId, offset, (double)normalized, serializedTypeTag);
                break;
            case FixedTagI64:
                WriteFixedValue(source, fieldId, offset, (long)normalized, serializedTypeTag);
                break;
            case FixedTagI16:
                WriteFixedValue(source, fieldId, offset, (short)normalized, serializedTypeTag);
                break;
            case FixedTagU32:
                WriteFixedValue(source, fieldId, offset, (uint)normalized, serializedTypeTag);
                break;
            case FixedTagU64:
                WriteFixedValue(source, fieldId, offset, (ulong)normalized, serializedTypeTag);
                break;
            case FixedTagVector2:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector2)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector3:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector3)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector4:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector4)normalized,
                    serializedTypeTag);
                break;
            case FixedTagQuaternion:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Quaternion)normalized,
                    serializedTypeTag);
                break;
            case FixedTagU8:
                WriteFixedValue(source, fieldId, offset, (byte)normalized, serializedTypeTag);
                break;
            case FixedTagI8:
                WriteFixedValue(source, fieldId, offset, (sbyte)normalized, serializedTypeTag);
                break;
            case FixedTagU16:
                WriteFixedValue(source, fieldId, offset, (ushort)normalized, serializedTypeTag);
                break;
            case FixedTagChar:
                WriteFixedValue(source, fieldId, offset, (char)normalized, serializedTypeTag);
                break;
            default:
                throw new ArgumentOutOfRangeException(
                    nameof(serializedTypeTag),
                    $"Serialized type tag {serializedTypeTag} cannot be written through boxed fixed storage.");
        }
    }

    public static ulong ReadFixedReferenceId(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset)
    {
        ulong referenceId = ReadFixedRaw<ulong>(source, fieldId, offset);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Fixed reference field contains RID {referenceId}, which exceeds {ReferenceAttachment.MaxReferenceId}.");
        }
        return referenceId;
    }

    internal static byte[] ReadFixedFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        int length)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (length < 0)
            throw new ArgumentOutOfRangeException(nameof(length));
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        byte[] result = cache.ReadFixedBytes(fieldId, offset, length).ToArray();
        RequireExactSourceAttachment(source, attachment);
        return result;
    }

    public static byte[] ReadDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName)
        => ReadDynamicFieldBytes(source, fieldId, fieldName, resolveReferences: false);

    internal static byte[] ReadDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        bool resolveReferences)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        ScriptCachedDynamicField field = resolveReferences
            ? cache.DynamicReferenceField(fieldId)
            : cache.DynamicField(fieldId);
        byte[] bytes = field.Bytes.ToArray();
        RequireExactSourceAttachment(source, attachment);
        return bytes;
    }

    public static void WriteDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        ReadOnlySpan<byte> value)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        cache.WriteDynamic(fieldId, value);
        RequireExactSourceAttachment(source, attachment);
    }


    private static ReferenceAttachment RequireAttached(IAcaciaReferenceObject source)
    {
        ReferenceAttachment attachment = source.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"Reference field storage requires an attached reference object; its current state is {attachment.State}.");
        }
        if (attachment.EntityBits == 0 ||
            attachment.TableOwnerId == 0 ||
            attachment.ReferenceId == 0 ||
            attachment.ReferenceId > ReferenceAttachment.MaxReferenceId ||
            attachment.TypeId == 0 ||
            attachment.LayoutId == 0)
        {
            throw new InvalidOperationException(
                "Reference field storage received an incomplete attached identity.");
        }
        return attachment;
    }

    private static void RequireExactSourceAttachment(
        IAcaciaReferenceObject source,
        ReferenceAttachment expected)
    {
        ReferenceAttachment actual = source.AcaciaReferenceAttachment;
        if (!actual.IsAttached || actual != expected)
        {
            throw new InvalidOperationException(
                "Reference object attachment changed during an exact native field-storage operation.");
        }
    }

    private static void RequireExactScriptSource(
        AcaciaScript source,
        ulong expectedEntityBits,
        ulong expectedScriptTypeId)
    {
        if (source.Entity.Inner.Bits != expectedEntityBits ||
            source.ScriptTypeId != expectedScriptTypeId)
        {
            throw new InvalidOperationException(
                "Script attachment changed during an exact native reference mutation.");
        }
    }

    private static void RequireScriptThread()
    {
        if (!ScriptThread.IsCurrent)
        {
            throw new InvalidOperationException(
                "Script reference fields may only be accessed on the engine's script thread.");
        }
    }

    private static void ValidateFixedValueType<T>(byte serializedTypeTag)
        where T : unmanaged
    {
        if (serializedTypeTag == FixedTagReferenceRid)
        {
            throw new InvalidOperationException(
                "RID fields cannot use generic fixed-value access; reads must use the RID helper and writes must use validated reference mutation APIs.");
        }

        int expectedWidth = serializedTypeTag switch
        {
            FixedTagBool or FixedTagU8 or FixedTagI8 => 1,
            FixedTagI16 or FixedTagU16 or FixedTagChar => 2,
            FixedTagF32 or FixedTagI32 or FixedTagU32 => 4,
            FixedTagF64 or FixedTagI64 or FixedTagU64 or FixedTagVector2 => 8,
            FixedTagVector3 => 12,
            FixedTagVector4 or
                FixedTagQuaternion or
                FixedTagAssetReference or
                FixedTagNodeReference => 16,
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} is not a supported fixed value tag."),
        };
        int actualWidth = Unsafe.SizeOf<T>();
        if (actualWidth != expectedWidth)
        {
            throw new InvalidOperationException(
                $"Managed fixed value width {actualWidth} does not match serialized type tag {serializedTypeTag} width {expectedWidth}.");
        }
    }

    internal static void WarnMissingFactoryOnce(ulong typeId, string canonicalTypeName)
    {
        Action<string>? warningSink = null;
        lock (Gate)
        {
            if (MissingFactoryWarnings.Add((typeId, canonicalTypeName)))
                warningSink = WarningSink;
        }

        warningSink?.Invoke(
            $"No managed reference factory is registered for '{canonicalTypeName}' (0x{typeId:X16}); the reference resolves to null.");
    }

    internal static int RegisteredFactoryCount
    {
        get
        {
            lock (Gate)
                return FactoriesById.Count;
        }
    }

    internal static void ResetForTests()
    {
        Reset(resetTestSeams: true);
    }

    internal static void ResetForReload()
    {
        Reset(resetTestSeams: false);
    }

    internal static void SetWarningSinkForTests(Action<string> warningSink)
    {
        ArgumentNullException.ThrowIfNull(warningSink);
        lock (Gate)
            WarningSink = warningSink;
    }

    private static void Reset(bool resetTestSeams)
    {
        lock (Gate)
        {
            FactoriesById.Clear();
            FactoriesByName.Clear();
            MissingFactoryWarnings.Clear();
            if (resetTestSeams)
            {
                WarningSink = static message => Debug.LogWarningAlways(message, "ScriptReference");
            }
        }
    }
}
