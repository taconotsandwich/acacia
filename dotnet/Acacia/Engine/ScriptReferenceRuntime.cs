using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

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
        string fieldName)
        => ScriptReferenceCollectionStorageBackend.For(source).ReadDynamicValue(
            fieldName,
            ScriptCollectionCodec<string>.CreateValue(13));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectDynamicString(
        IAcaciaReferenceObject source,
        string fieldName,
        string? value)
        => ScriptReferenceCollectionStorageBackend.For(source).WriteDynamicValue(
            fieldName,
            value!,
            ScriptCollectionCodec<string>.CreateValue(13));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static int ReadReferenceObjectArrayLength<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayLength(
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T ReadReferenceObjectArrayElement<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        int index,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayElement(
                fieldName,
                index,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectArrayElement<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        int index,
        T value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .WriteArrayElement(
                fieldName,
                index,
                value,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectArray<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        T[]? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeArray(
                fieldName,
                value,
                CreateCollectionRoleCodec(
                    elementTag, encodeElement, decodeElement, isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T[]? ReadReferenceObjectArraySnapshot<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeArray(
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static List<T>? ReadReferenceObjectListSnapshot<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeList(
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
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeSet(
                fieldName,
                CreateCollectionRoleCodec(
                    elementTag,
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        List<T>? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeList(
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
        string fieldName,
        HashSet<T>? value,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeSet(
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
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayLength(
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T ReadReferenceObjectReferenceAggregateArrayElement<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        int index,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadArrayElement(
                fieldName,
                index,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteReferenceObjectReferenceAggregateArrayElement<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        int index,
        T value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .WriteArrayElement(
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
        string fieldName,
        T[]? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeArray(
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static T[]? ReadReferenceObjectReferenceAggregateArraySnapshot<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeArray(
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static List<T>? ReadReferenceObjectReferenceAggregateListSnapshot<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeList(
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static Dictionary<TKey, TValue>?
        ReadReferenceObjectReferenceAggregateDictionaryValueSnapshot<TKey, TValue>(
            IAcaciaReferenceObject source,
            string fieldName,
            byte keyTag,
            Func<TKey, byte[]>? encodeKey,
            Func<byte[], TKey>? decodeKey,
            AcaciaReferenceValueEncoder<TValue> encodeValue,
            AcaciaReferenceAggregateDecoder<TValue> decodeValue)
        where TKey : notnull
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeDictionary(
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
            string fieldName,
            AcaciaReferenceValueEncoder<T> encodeElement,
            AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReadWholeSet(
                fieldName,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        List<T>? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeList(
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: false));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteWholeReferenceObjectReferenceAggregateDictionaryValue<TKey, TValue>(
        IAcaciaReferenceObject source,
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
        string fieldName,
        HashSet<T>? value,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement)
        => ScriptReferenceCollectionStorageBackend.For(source)
            .ReplaceWholeSet(
                fieldName,
                value,
                AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                    encodeElement,
                    decodeElement,
                    isHashRole: true));

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptList<T> CreateReferenceObjectListView<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        List<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateList(
            source,
            fieldName,
            elementTag,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptList<T> CreateReferenceObjectReferenceAggregateListView<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        List<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateReferenceAggregateList(
            source,
            fieldName,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptDictionary<TKey, TValue> CreateReferenceObjectDictionaryView<TKey, TValue>(
        IAcaciaReferenceObject source,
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
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        HashSet<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateHashSet(
            source,
            fieldName,
            elementTag,
            encodeElement,
            decodeElement,
            managedScratch);

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static AcaciaScriptHashSet<T> CreateReferenceObjectReferenceAggregateHashSetView<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        HashSet<T>? managedScratch)
        => ScriptReferenceCollectionViewRegistry.CreateReferenceAggregateHashSet(
            source,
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
    private const uint MutationFlagCreatedTable = 1;
    private const uint MutationFlagNoTable = 2;

    private sealed class FactoryEntry
    {
        internal ulong TypeId { get; }
        internal string CanonicalTypeName { get; }
        internal Func<object> Factory { get; }

        internal FactoryEntry(ulong typeId, string canonicalTypeName, Func<object> factory)
        {
            TypeId = typeId;
            CanonicalTypeName = canonicalTypeName;
            Factory = factory;
        }
    }

    private sealed class ManagedAdoptionHandle
    {
        internal ManagedGCHandle Handle { get; }
        internal ulong Value { get; }
        internal bool Installed { get; set; }

        internal ManagedAdoptionHandle(ManagedGCHandle handle, ulong value)
        {
            Handle = handle;
            Value = value;
        }
    }

    private sealed class FixedBlobCache
    {
        internal ulong EntityBits { get; private set; }
        internal ulong TableOwnerId { get; private set; }
        internal ulong ReferenceId { get; private set; }
        internal ulong TypeId { get; private set; }
        internal ulong LayoutId { get; private set; }
        internal ulong Revision { get; private set; }
        internal IntPtr Base { get; private set; }
        internal int Length { get; private set; }
        internal bool Fetched { get; private set; }

        internal bool Matches(ReferenceAttachment attachment, ulong revision) =>
            Fetched &&
            EntityBits == attachment.EntityBits &&
            TableOwnerId == attachment.TableOwnerId &&
            ReferenceId == attachment.ReferenceId &&
            TypeId == attachment.TypeId &&
            LayoutId == attachment.LayoutId &&
            Revision == revision;

        internal void Store(
            ReferenceAttachment attachment,
            ScriptReferenceFixedBlobView view)
        {
            EntityBits = attachment.EntityBits;
            TableOwnerId = attachment.TableOwnerId;
            ReferenceId = attachment.ReferenceId;
            TypeId = attachment.TypeId;
            LayoutId = attachment.LayoutId;
            Revision = view.Revision;
            Base = view.Base;
            Length = view.Length;
            Fetched = true;
        }

        internal void Reset()
        {
            EntityBits = 0;
            TableOwnerId = 0;
            ReferenceId = 0;
            TypeId = 0;
            LayoutId = 0;
            Revision = 0;
            Base = IntPtr.Zero;
            Length = 0;
            Fetched = false;
        }
    }

    private static readonly object Gate = new();
    private static readonly Dictionary<ulong, FactoryEntry> FactoriesById = new();
    private static readonly Dictionary<string, FactoryEntry> FactoriesByName =
        new(StringComparer.Ordinal);
    private static readonly HashSet<(ulong TypeId, string CanonicalTypeName)> MissingFactoryWarnings =
        new();
    private static ConditionalWeakTable<IAcaciaReferenceObject, FixedBlobCache> FixedBlobCaches =
        new();
    private static IScriptReferenceNativeBridge NativeBridge = FfiScriptReferenceNativeBridge.Instance;
    private static Action<string> WarningSink = static message =>
        Debug.LogWarningAlways(message, "ScriptReference");

    public static void RegisterFactory(
        ulong typeId,
        string canonicalTypeName,
        Func<object> factory)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId), "A reference factory needs a non-zero canonical type ID.");
        ArgumentException.ThrowIfNullOrWhiteSpace(canonicalTypeName);
        ArgumentNullException.ThrowIfNull(factory);

        lock (Gate)
        {
            bool hasId = FactoriesById.TryGetValue(typeId, out FactoryEntry? byId);
            bool hasName = FactoriesByName.TryGetValue(canonicalTypeName, out FactoryEntry? byName);
            if (!hasId && !hasName)
            {
                var entry = new FactoryEntry(typeId, canonicalTypeName, factory);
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
        return ReferenceFactoryResult.Created(reference);
    }

    public static IAcaciaReferenceObject? ResolveScriptField(
        ulong entityBits,
        ulong scriptTypeId,
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong targetReferenceId)
    {
        if (scriptTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(scriptTypeId), "A script reference source needs a non-zero script type ID.");

        return Resolve(
            new ScriptReferenceResolveRequest(
                entityBits,
                ScriptReferenceOwnerKind.Script,
                scriptTypeId,
                SourceTableOwnerId: 0,
                SourceReferenceId: 0,
                fieldName,
                role,
                aggregatePath,
                targetReferenceId),
            sourceReference: null,
            sourceAttachment: default);
    }

    public static IAcaciaReferenceObject? ResolveReferenceField(
        IAcaciaReferenceObject source,
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong targetReferenceId)
    {
        ArgumentNullException.ThrowIfNull(source);
        ReferenceAttachment attachment = source.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"A reference field can only be resolved from an attached reference object; its current state is {attachment.State}.");
        }

        return Resolve(
            new ScriptReferenceResolveRequest(
                attachment.EntityBits,
                ScriptReferenceOwnerKind.Reference,
                attachment.TypeId,
                attachment.TableOwnerId,
                attachment.ReferenceId,
                fieldName,
                role,
                aggregatePath,
                targetReferenceId),
            source,
            attachment);
    }

    public static T? ReadReferenceField<T>(
        IAcaciaReferenceObject source,
        int offset,
        string storageName)
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ulong referenceId = ReadFixedReferenceId(source, offset);
        IAcaciaReferenceObject? resolved = ResolveReferenceField(
            source,
            storageName,
            ReferenceFieldRole.Fixed,
            aggregatePath: null,
            referenceId);
        if (resolved is null)
            return null;
        if (resolved is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned a managed object incompatible with serialized field '{storageName}'.");
    }

    public static void WriteReferenceField<T>(
        IAcaciaReferenceObject source,
        int offset,
        string storageName,
        T? value)
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ulong expectedPreviousReferenceId = ReadFixedReferenceId(source, offset);
        ReferenceAttachment attachment = RequireAttached(source);
        var writer = new ScriptReferenceMutationWriter(
            attachment.EntityBits,
            attachment.TableOwnerId);
        writer.AddReferencePatch(storageName, expectedPreviousReferenceId, value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    internal static void WriteScriptReferenceField(
        AcaciaScript source,
        string storageName,
        ulong expectedPreviousReferenceId,
        object? value)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId: 0);
        writer.AddReferencePatch(storageName, expectedPreviousReferenceId, value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    internal static ulong SubmitCapturedMutation(
        IAcaciaReferenceObject source,
        ScriptReferenceCapturedMutation mutation)
    {
        ArgumentNullException.ThrowIfNull(source);
        ReferenceAttachment attachment = RequireAttached(source);
        var nativeSource = new ScriptReferenceMutationSource(
            attachment.EntityBits,
            ScriptReferenceOwnerKind.Reference,
            attachment.TypeId,
            attachment.TableOwnerId,
            attachment.ReferenceId);
        return SubmitCapturedMutationCore(
            nativeSource,
            mutation,
            () => RequireExactSourceAttachment(source, attachment));
    }

    internal static ulong SubmitCapturedMutation(
        AcaciaScript source,
        ScriptReferenceCapturedMutation mutation)
    {
        ArgumentNullException.ThrowIfNull(source);
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        var nativeSource = new ScriptReferenceMutationSource(
            entityBits,
            ScriptReferenceOwnerKind.Script,
            scriptTypeId,
            TableOwnerId: 0,
            ReferenceId: 0);
        return SubmitCapturedMutationCore(
            nativeSource,
            mutation,
            () => RequireExactScriptSource(source, entityBits, scriptTypeId));
    }

    internal static ulong GetReferenceTableRevision(
        ulong entityBits,
        ulong tableOwnerId)
    {
        RequireScriptThread();
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits));
        if (tableOwnerId == 0)
            throw new ArgumentOutOfRangeException(nameof(tableOwnerId));
        IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();
        StatusCode status = nativeBridge.GetTableRevision(
            entityBits,
            tableOwnerId,
            out ulong revision);
        if (status != StatusCode.Ok)
        {
            throw NativeFailure(
                "table-revision probe",
                status,
                nativeBridge.TakeLastErrorDetail());
        }
        if (revision == 0)
            throw new InvalidOperationException("Native reference table returned reserved revision zero.");
        return revision;
    }

    internal static byte[] ReadScriptMutationFieldBytes(
        AcaciaScript source,
        string fieldName)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ulong entityBits = source.Entity.Inner.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        if (entityBits == 0)
            throw new InvalidOperationException("A script mutation-field read requires an attached entity.");
        IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();

        RequireExactScriptSource(source, entityBits, scriptTypeId);
        StatusCode status = nativeBridge.GetScriptMutationField(
            entityBits,
            scriptTypeId,
            fieldName,
            destination: null,
            out int requiredLength);
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        if (status != StatusCode.Ok)
        {
            throw NativeFailure(
                "script mutation-field length query",
                status,
                nativeBridge.TakeLastErrorDetail());
        }
        if (requiredLength < 0)
            throw new InvalidOperationException("Native script mutation-field query returned a negative length.");
        if (requiredLength == 0)
            return Array.Empty<byte>();

        var bytes = new byte[requiredLength];
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        status = nativeBridge.GetScriptMutationField(
            entityBits,
            scriptTypeId,
            fieldName,
            bytes,
            out int copiedLength);
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        if (status != StatusCode.Ok)
        {
            throw NativeFailure(
                "script mutation-field copy",
                status,
                nativeBridge.TakeLastErrorDetail());
        }
        if (copiedLength != bytes.Length)
        {
            throw new InvalidOperationException(
                $"Native script mutation-field copy returned {copiedLength} bytes after querying {bytes.Length} bytes.");
        }
        return bytes;
    }

    public static T ReadFixedValue<T>(
        IAcaciaReferenceObject source,
        int offset,
        byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            ValidateFixedValueType<T>(serializedTypeTag);
            return ReadFixedRaw<T>(source, offset);
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static object ReadFixedValueBoxed(
        IAcaciaReferenceObject source,
        int offset,
        byte serializedTypeTag,
        Type managedType)
    {
        ArgumentNullException.ThrowIfNull(managedType);
        object value = serializedTypeTag switch
        {
            FixedTagF32 => ReadFixedValue<float>(source, offset, serializedTypeTag),
            FixedTagI32 => ReadFixedValue<int>(source, offset, serializedTypeTag),
            FixedTagBool => ReadFixedValue<bool>(source, offset, serializedTypeTag),
            FixedTagF64 => ReadFixedValue<double>(source, offset, serializedTypeTag),
            FixedTagI64 => ReadFixedValue<long>(source, offset, serializedTypeTag),
            FixedTagI16 => ReadFixedValue<short>(source, offset, serializedTypeTag),
            FixedTagU32 => ReadFixedValue<uint>(source, offset, serializedTypeTag),
            FixedTagU64 => ReadFixedValue<ulong>(source, offset, serializedTypeTag),
            FixedTagVector2 => ReadFixedValue<System.Numerics.Vector2>(
                source, offset, serializedTypeTag),
            FixedTagVector3 => ReadFixedValue<System.Numerics.Vector3>(
                source, offset, serializedTypeTag),
            FixedTagVector4 => ReadFixedValue<System.Numerics.Vector4>(
                source, offset, serializedTypeTag),
            FixedTagQuaternion => ReadFixedValue<System.Numerics.Quaternion>(
                source, offset, serializedTypeTag),
            FixedTagU8 => ReadFixedValue<byte>(source, offset, serializedTypeTag),
            FixedTagI8 => ReadFixedValue<sbyte>(source, offset, serializedTypeTag),
            FixedTagU16 => ReadFixedValue<ushort>(source, offset, serializedTypeTag),
            FixedTagChar => ReadFixedValue<char>(source, offset, serializedTypeTag),
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} cannot be read through boxed fixed storage."),
        };
        return managedType.IsEnum ? Enum.ToObject(managedType, value) : value;
    }

    private static T ReadFixedRaw<T>(
        IAcaciaReferenceObject source,
        int offset)
        where T : unmanaged
    {
        FixedBlobCache cache = GetFixedBlob(source);
        try
        {
            int width = Unsafe.SizeOf<T>();
            ValidateFixedRange(offset, width, cache.Length);
            unsafe
            {
                T value = Unsafe.ReadUnaligned<T>((void*)IntPtr.Add(cache.Base, offset));
                RequireCachedAttachment(source, cache);
                return value;
            }
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    public static void WriteFixedValue<T>(
        IAcaciaReferenceObject source,
        int offset,
        T value,
        byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            ValidateFixedValueType<T>(serializedTypeTag);
            cache = GetFixedBlob(source);
            int width = Unsafe.SizeOf<T>();
            ValidateFixedRange(offset, width, cache.Length);
            unsafe
            {
                Unsafe.WriteUnaligned((void*)IntPtr.Add(cache.Base, offset), value);
            }
            RequireCachedAttachment(source, cache);
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteFixedValueBoxed(
        IAcaciaReferenceObject source,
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
                WriteFixedValue(source, offset, (float)normalized, serializedTypeTag);
                break;
            case FixedTagI32:
                WriteFixedValue(source, offset, (int)normalized, serializedTypeTag);
                break;
            case FixedTagBool:
                WriteFixedValue(source, offset, (bool)normalized, serializedTypeTag);
                break;
            case FixedTagF64:
                WriteFixedValue(source, offset, (double)normalized, serializedTypeTag);
                break;
            case FixedTagI64:
                WriteFixedValue(source, offset, (long)normalized, serializedTypeTag);
                break;
            case FixedTagI16:
                WriteFixedValue(source, offset, (short)normalized, serializedTypeTag);
                break;
            case FixedTagU32:
                WriteFixedValue(source, offset, (uint)normalized, serializedTypeTag);
                break;
            case FixedTagU64:
                WriteFixedValue(source, offset, (ulong)normalized, serializedTypeTag);
                break;
            case FixedTagVector2:
                WriteFixedValue(
                    source,
                    offset,
                    (System.Numerics.Vector2)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector3:
                WriteFixedValue(
                    source,
                    offset,
                    (System.Numerics.Vector3)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector4:
                WriteFixedValue(
                    source,
                    offset,
                    (System.Numerics.Vector4)normalized,
                    serializedTypeTag);
                break;
            case FixedTagQuaternion:
                WriteFixedValue(
                    source,
                    offset,
                    (System.Numerics.Quaternion)normalized,
                    serializedTypeTag);
                break;
            case FixedTagU8:
                WriteFixedValue(source, offset, (byte)normalized, serializedTypeTag);
                break;
            case FixedTagI8:
                WriteFixedValue(source, offset, (sbyte)normalized, serializedTypeTag);
                break;
            case FixedTagU16:
                WriteFixedValue(source, offset, (ushort)normalized, serializedTypeTag);
                break;
            case FixedTagChar:
                WriteFixedValue(source, offset, (char)normalized, serializedTypeTag);
                break;
            default:
                throw new ArgumentOutOfRangeException(
                    nameof(serializedTypeTag),
                    $"Serialized type tag {serializedTypeTag} cannot be written through boxed fixed storage.");
        }
    }

    public static ulong ReadFixedReferenceId(
        IAcaciaReferenceObject source,
        int offset)
    {
        ulong referenceId = ReadFixedRaw<ulong>(source, offset);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            ResetFixedBlobCache(source);
            throw new InvalidOperationException(
                $"Fixed reference field contains RID {referenceId}, which exceeds {ReferenceAttachment.MaxReferenceId}.");
        }
        return referenceId;
    }

    internal static byte[] ReadFixedFieldBytes(
        IAcaciaReferenceObject source,
        int offset,
        int length)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (length < 0)
            throw new ArgumentOutOfRangeException(nameof(length));
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            cache = GetFixedBlob(source);
            ValidateFixedRange(offset, length, cache.Length);
            var result = new byte[length];
            unsafe
            {
                new ReadOnlySpan<byte>(
                    (void*)IntPtr.Add(cache.Base, offset),
                    length).CopyTo(result);
            }
            RequireCachedAttachment(source, cache);
            return result;
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    public static byte[] ReadDynamicFieldBytes(
        IAcaciaReferenceObject source,
        string fieldName)
    {
        ArgumentNullException.ThrowIfNull(source);
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
            RequireScriptThread();
            ReferenceAttachment attachment = RequireAttached(source);
            IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();

            RequireExactSourceAttachment(source, attachment);
            StatusCode status = nativeBridge.GetDynamicField(
                attachment,
                fieldName,
                destination: null,
                out int requiredLength);
            RequireExactSourceAttachment(source, attachment);
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "dynamic-field length query",
                    status,
                    nativeBridge.TakeLastErrorDetail());
            if (requiredLength < 0)
            {
                throw new InvalidOperationException(
                    "Native script reference dynamic-field query returned a negative length.");
            }
            if (requiredLength == 0)
                return Array.Empty<byte>();

            var bytes = new byte[requiredLength];
            RequireExactSourceAttachment(source, attachment);
            status = nativeBridge.GetDynamicField(
                attachment,
                fieldName,
                bytes,
                out int copiedLength);
            RequireExactSourceAttachment(source, attachment);
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "dynamic-field copy",
                    status,
                    nativeBridge.TakeLastErrorDetail());
            if (copiedLength != bytes.Length)
            {
                throw new InvalidOperationException(
                    $"Native script reference dynamic-field copy returned {copiedLength} bytes after querying {bytes.Length} bytes.");
            }
            return bytes;
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    public static void WriteDynamicFieldBytes(
        IAcaciaReferenceObject source,
        string fieldName,
        ReadOnlySpan<byte> value)
    {
        ArgumentNullException.ThrowIfNull(source);
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
            RequireScriptThread();
            ReferenceAttachment attachment = RequireAttached(source);
            IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();

            RequireExactSourceAttachment(source, attachment);
            StatusCode status = nativeBridge.SetDynamicField(attachment, fieldName, value);
            RequireExactSourceAttachment(source, attachment);
            cache.Reset();
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "dynamic-field replacement",
                    status,
                    nativeBridge.TakeLastErrorDetail());
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    private static IAcaciaReferenceObject? Resolve(
        ScriptReferenceResolveRequest request,
        IAcaciaReferenceObject? sourceReference,
        ReferenceAttachment sourceAttachment)
    {
        RequireScriptThread();
        ValidateRequest(request);

        IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();

        RequireOptionalSourceAttachment(sourceReference, sourceAttachment);
        StatusCode status = nativeBridge.Resolve(request, out ScriptReferenceResolvedView view);
        RequireOptionalSourceAttachment(sourceReference, sourceAttachment);
        if (status != StatusCode.Ok)
            throw NativeFailure("resolution", status, nativeBridge.TakeLastErrorDetail());

        if (request.TargetReferenceId == 0)
        {
            if (!view.IsZero)
            {
                throw new InvalidOperationException(
                    "Native script reference resolution returned a non-zero view for the null reference ID.");
            }
            return null;
        }

        ValidateResolvedView(request, view);
        if (view.GcHandle != 0)
            return ResolveExistingHandle(request.EntityBits, view, view.GcHandle);

        ReferenceFactoryResult factoryResult = Create(view.ConcreteTypeId, view.CanonicalTypeName!);
        if (!factoryResult.Found)
        {
            WarnMissingFactoryOnce(view.ConcreteTypeId, view.CanonicalTypeName!);
            return null;
        }

        IAcaciaReferenceObject candidate = factoryResult.Reference!;
        candidate.BindAcaciaReference(
            request.EntityBits,
            view.TableOwnerId,
            view.ReferenceId,
            view.ConcreteTypeId,
            view.LayoutId);
        RequireExactAttachment(candidate, request.EntityBits, view, ReferenceAttachmentState.Attached);

        ManagedGCHandle candidateHandle = ManagedGCHandle.Alloc(candidate, GCHandleType.Normal);
        ulong candidateHandleValue = ToHandleValue(candidateHandle);
        if (candidateHandleValue == 0)
        {
            candidateHandle.Free();
            InvalidateCandidate(candidate, request.EntityBits, view);
            throw new InvalidOperationException("Managed reference handle allocation returned the reserved zero handle.");
        }

        bool installed = false;
        try
        {
            RequireOptionalSourceAttachment(sourceReference, sourceAttachment);
            RequireExactAttachment(candidate, request.EntityBits, view, ReferenceAttachmentState.Attached);
            status = nativeBridge.TryInstallGcHandle(
                request.EntityBits,
                view,
                candidateHandleValue,
                out ulong winnerHandle);
            RequireOptionalSourceAttachment(sourceReference, sourceAttachment);
            RequireExactAttachment(candidate, request.EntityBits, view, ReferenceAttachmentState.Attached);
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "GC-handle installation",
                    status,
                    nativeBridge.TakeLastErrorDetail());
            if (winnerHandle == 0)
            {
                throw new InvalidOperationException(
                    "Native script reference handle installation returned the reserved zero winner.");
            }
            if (winnerHandle == candidateHandleValue)
            {
                installed = true;
                return candidate;
            }

            InvalidateCandidate(candidate, request.EntityBits, view);
            return ResolveExistingHandle(request.EntityBits, view, winnerHandle);
        }
        finally
        {
            if (!installed)
            {
                try
                {
                    if (candidate.AcaciaReferenceAttachment.IsAttached)
                        InvalidateCandidate(candidate, request.EntityBits, view);
                }
                finally
                {
                    candidateHandle.Free();
                }
            }
        }
    }

    private static ulong SubmitCapturedMutationCore(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        Action requireExactSource)
    {
        RequireScriptThread();
        ValidateMutationSource(source);
        ArgumentNullException.ThrowIfNull(mutation);
        ArgumentNullException.ThrowIfNull(requireExactSource);
        ValidateCapturedMutationSource(source, mutation);

        IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();
        requireExactSource();
        StatusCode status = nativeBridge.ApplyMutation(
            source,
            mutation,
            out ScriptReferenceMutationResult? result);
        if (status != StatusCode.Ok)
        {
            requireExactSource();
            throw NativeFailure("reference mutation", status, nativeBridge.TakeLastErrorDetail());
        }
        if (result is null)
        {
            requireExactSource();
            throw new InvalidOperationException("Native reference mutation returned no result.");
        }

        var handles = new List<ManagedAdoptionHandle>(mutation.Nodes.Length);
        var boundReferences = new List<(IAcaciaReferenceObject Reference, ScriptReferenceAdoptedIdentity Identity)>(
            mutation.Nodes.Length);
        bool rollbackSucceeded = false;
        HashSet<ulong>? rollbackHandles = null;
        try
        {
            requireExactSource();
            ValidateMutationResult(source, mutation, result);
            for (int index = 0; index < mutation.Nodes.Length; index++)
            {
                ScriptReferenceCapturedMutationNode node = mutation.Nodes[index];
                ScriptReferenceAdoptedIdentity identity = result.Adopted[index];
                node.Reference.BindAcaciaReference(
                    source.EntityBits,
                    identity.TableOwnerId,
                    identity.ReferenceId,
                    identity.ConcreteTypeId,
                    identity.LayoutId);
                RequireExactAttachment(node.Reference, source.EntityBits, identity, ReferenceAttachmentState.Attached);
                boundReferences.Add((node.Reference, identity));
            }

            for (int index = 0; index < mutation.Nodes.Length; index++)
            {
                ScriptReferenceCapturedMutationNode node = mutation.Nodes[index];
                ScriptReferenceAdoptedIdentity identity = result.Adopted[index];
                ManagedGCHandle managedHandle = ManagedGCHandle.Alloc(node.Reference, GCHandleType.Normal);
                ulong handleValue = ToHandleValue(managedHandle);
                var adoptionHandle = new ManagedAdoptionHandle(managedHandle, handleValue);
                handles.Add(adoptionHandle);
                if (handleValue == 0)
                    throw new InvalidOperationException("Managed reference handle allocation returned the reserved zero handle.");

                var view = new ScriptReferenceResolvedView(
                    identity.TableOwnerId,
                    identity.ReferenceId,
                    identity.ConcreteTypeId,
                    identity.LayoutId,
                    GcHandle: 0,
                    CanonicalTypeName: null);
                requireExactSource();
                RequireExactAttachment(node.Reference, source.EntityBits, identity, ReferenceAttachmentState.Attached);
                status = nativeBridge.TryInstallGcHandle(
                    source.EntityBits,
                    view,
                    handleValue,
                    out ulong winnerHandle);
                requireExactSource();
                RequireExactAttachment(node.Reference, source.EntityBits, identity, ReferenceAttachmentState.Attached);
                if (status != StatusCode.Ok)
                    throw NativeFailure("adopted GC-handle installation", status, nativeBridge.TakeLastErrorDetail());
                if (winnerHandle != handleValue)
                {
                    throw new InvalidOperationException(
                        $"Newly adopted RID {identity.ReferenceId} already had a different managed GC handle.");
                }
                adoptionHandle.Installed = true;
            }

            for (int index = 0; index < mutation.Nodes.Length; index++)
            {
                ScriptReferenceCapturedMutationNode node = mutation.Nodes[index];
                ScriptReferenceAdoptedIdentity identity = result.Adopted[index];
                node.Reference.ClearAcaciaReferenceScratch();
                RequireExactAttachment(node.Reference, source.EntityBits, identity, ReferenceAttachmentState.Attached);
            }
        }
        catch (Exception adoptionError)
        {
            Exception? rollbackError = null;
            try
            {
                requireExactSource();
                StatusCode rollbackStatus = nativeBridge.RollbackMutation(
                    source,
                    mutation,
                    result.Token,
                    out ScriptReferenceCollectedIdentity[] collected);
                requireExactSource();
                if (rollbackStatus != StatusCode.Ok)
                {
                    rollbackError = NativeFailure(
                        "reference mutation rollback",
                        rollbackStatus,
                        nativeBridge.TakeLastErrorDetail());
                }
                else
                {
                    rollbackSucceeded = true;
                    rollbackHandles = collected
                        .Where(static identity => identity.GcHandle != 0)
                        .Select(static identity => identity.GcHandle)
                        .ToHashSet();
                    _ = DrainCollectedCore(source.EntityBits, collected);
                }
            }
            catch (Exception error)
            {
                rollbackError = error;
            }

            var cleanupErrors = new List<Exception>();
            foreach (ManagedAdoptionHandle handle in handles)
            {
                bool nativeStillOwns = handle.Installed && !rollbackSucceeded;
                bool drained = rollbackHandles?.Contains(handle.Value) == true;
                if (!nativeStillOwns && !drained)
                {
                    try
                    {
                        handle.Handle.Free();
                    }
                    catch (Exception error)
                    {
                        cleanupErrors.Add(error);
                    }
                }
            }
            if (rollbackSucceeded)
            {
                foreach ((IAcaciaReferenceObject reference, ScriptReferenceAdoptedIdentity identity) in boundReferences)
                {
                    ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
                    if (attachment.IsAttached)
                    {
                        try
                        {
                            InvalidateAdoptedReference(reference, source.EntityBits, identity);
                        }
                        catch (Exception error)
                        {
                            cleanupErrors.Add(error);
                        }
                    }
                    else if (!attachment.IsDetached && !attachment.IsCollected)
                    {
                        cleanupErrors.Add(new InvalidOperationException(
                            $"Adopted RID {identity.ReferenceId} entered an unknown attachment state during rollback."));
                    }
                }
            }

            if (rollbackError is not null || cleanupErrors.Count != 0)
            {
                var errors = new List<Exception> { adoptionError };
                if (rollbackError is not null)
                    errors.Add(rollbackError);
                errors.AddRange(cleanupErrors);
                throw new AggregateException("Managed reference mutation failed and rollback was not clean.", errors);
            }
            throw;
        }

        bool noTable = result.Token.Flags == MutationFlagNoTable;
        if (!noTable)
            CollectUnreachable(nativeBridge, source.EntityBits, result.Token.TableOwnerId);
        requireExactSource();
        return noTable ? 0 : result.Token.TableOwnerId;
    }

    private static void CollectUnreachable(
        IScriptReferenceNativeBridge nativeBridge,
        ulong entityBits,
        ulong tableOwnerId)
    {
        StatusCode status = nativeBridge.Collect(entityBits, tableOwnerId, out ScriptReferenceCollectedIdentity[] collected);
        if (status != StatusCode.Ok)
            throw NativeFailure("garbage collection", status, nativeBridge.TakeLastErrorDetail());
        _ = DrainCollectedCore(entityBits, collected);
    }

    private static FixedBlobCache GetFixedBlob(IAcaciaReferenceObject source)
    {
        ArgumentNullException.ThrowIfNull(source);
        FixedBlobCache cache = GetOrCreateFixedBlobCache(source);
        try
        {
            RequireScriptThread();
            ReferenceAttachment attachment = RequireAttached(source);
            IScriptReferenceNativeBridge nativeBridge = GetNativeBridge();

            RequireExactSourceAttachment(source, attachment);
            StatusCode status = nativeBridge.GetTableRevision(
                attachment.EntityBits,
                attachment.TableOwnerId,
                out ulong revision);
            RequireExactSourceAttachment(source, attachment);
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "table-revision probe",
                    status,
                    nativeBridge.TakeLastErrorDetail());
            if (cache.Matches(attachment, revision))
                return cache;

            RequireExactSourceAttachment(source, attachment);
            status = nativeBridge.GetFixedBlob(attachment, out ScriptReferenceFixedBlobView view);
            RequireExactSourceAttachment(source, attachment);
            if (status != StatusCode.Ok)
                throw NativeFailure(
                    "fixed-blob fetch",
                    status,
                    nativeBridge.TakeLastErrorDetail());
            if (view.Length < 0 ||
                (view.Length == 0 && view.Base != IntPtr.Zero) ||
                (view.Length != 0 && view.Base == IntPtr.Zero))
            {
                throw new InvalidOperationException(
                    "Native script reference fixed-blob fetch returned an invalid pointer/length pair.");
            }
            if (view.Revision != revision)
            {
                throw new InvalidOperationException(
                    $"Native script reference fixed-blob revision changed from {revision} to {view.Revision} during one synchronous access.");
            }

            cache.Store(attachment, view);
            return cache;
        }
        catch
        {
            cache.Reset();
            throw;
        }
    }

    private static FixedBlobCache GetOrCreateFixedBlobCache(IAcaciaReferenceObject source)
    {
        ConditionalWeakTable<IAcaciaReferenceObject, FixedBlobCache> caches;
        lock (Gate)
            caches = FixedBlobCaches;
        return caches.GetValue(source, static _ => new FixedBlobCache());
    }

    private static void ResetFixedBlobCache(IAcaciaReferenceObject source)
    {
        GetOrCreateFixedBlobCache(source).Reset();
    }

    private static IScriptReferenceNativeBridge GetNativeBridge()
    {
        lock (Gate)
            return NativeBridge;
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

    private static void RequireCachedAttachment(
        IAcaciaReferenceObject source,
        FixedBlobCache cache)
    {
        ReferenceAttachment attachment = source.AcaciaReferenceAttachment;
        if (!attachment.IsAttached ||
            attachment.EntityBits != cache.EntityBits ||
            attachment.TableOwnerId != cache.TableOwnerId ||
            attachment.ReferenceId != cache.ReferenceId ||
            attachment.TypeId != cache.TypeId ||
            attachment.LayoutId != cache.LayoutId)
        {
            throw new InvalidOperationException(
                "Reference object attachment changed while using its revision-bounded fixed blob.");
        }
    }

    private static void RequireOptionalSourceAttachment(
        IAcaciaReferenceObject? source,
        ReferenceAttachment expected)
    {
        if (source is not null)
            RequireExactSourceAttachment(source, expected);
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

    private static void ValidateFixedRange(int offset, int width, int length)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset), "A fixed reference field offset cannot be negative.");
        if (width <= 0)
            throw new ArgumentOutOfRangeException(nameof(width), "A fixed reference field width must be positive.");
        if (length < width || offset > length - width)
        {
            throw new ArgumentOutOfRangeException(
                nameof(offset),
                $"Fixed reference field range [{offset}, {checked((long)offset + width)}) exceeds blob length {length}.");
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

    private static void ValidateRequest(ScriptReferenceResolveRequest request)
    {
        if (request.EntityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(request), "A script reference source needs a non-zero entity.");
        if (request.SourceOwnerTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(request), "A script reference source needs a non-zero owner type ID.");
        ArgumentException.ThrowIfNullOrWhiteSpace(request.FieldName);
        if (!Enum.IsDefined(request.Role))
            throw new ArgumentOutOfRangeException(nameof(request), $"Unknown script reference field role {request.Role}.");
        if (request.Role == ReferenceFieldRole.Fixed && request.AggregatePath is not null)
        {
            throw new ArgumentException(
                "A fixed script reference field cannot name an aggregate path.",
                nameof(request));
        }
        if (request.AggregatePath is not null && request.AggregatePath.Length == 0)
            throw new ArgumentException("An aggregate path cannot be empty.", nameof(request));
        if (request.TargetReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new ArgumentOutOfRangeException(
                nameof(request),
                $"A target reference ID must be in the range 0..{ReferenceAttachment.MaxReferenceId}.");
        }

        switch (request.SourceOwnerKind)
        {
            case ScriptReferenceOwnerKind.Script when
                request.SourceTableOwnerId == 0 && request.SourceReferenceId == 0:
                break;
            case ScriptReferenceOwnerKind.Reference when
                request.SourceTableOwnerId != 0 &&
                request.SourceReferenceId != 0 &&
                request.SourceReferenceId <= ReferenceAttachment.MaxReferenceId:
                break;
            case ScriptReferenceOwnerKind.Script:
                throw new InvalidOperationException(
                    "A script reference source must use table owner ID zero and reference ID zero.");
            case ScriptReferenceOwnerKind.Reference:
                throw new InvalidOperationException(
                    "A reference-object source must use a non-zero table owner ID and a valid non-zero reference ID.");
            default:
                throw new ArgumentOutOfRangeException(nameof(request), "Unknown script reference owner kind.");
        }
    }

    private static void ValidateMutationSource(ScriptReferenceMutationSource source)
    {
        if (source.EntityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(source), "A reference mutation source needs a non-zero entity.");
        if (source.OwnerTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(source), "A reference mutation source needs a non-zero owner type ID.");
        switch (source.OwnerKind)
        {
            case ScriptReferenceOwnerKind.Script when
                source.TableOwnerId == 0 && source.ReferenceId == 0:
                break;
            case ScriptReferenceOwnerKind.Reference when
                source.TableOwnerId != 0 &&
                source.ReferenceId != 0 &&
                source.ReferenceId <= ReferenceAttachment.MaxReferenceId:
                break;
            case ScriptReferenceOwnerKind.Script:
                throw new InvalidOperationException(
                    "A script reference mutation source must use table owner ID zero and reference ID zero.");
            case ScriptReferenceOwnerKind.Reference:
                throw new InvalidOperationException(
                    "A reference-object mutation source must use a non-zero owner and valid RID.");
            default:
                throw new ArgumentOutOfRangeException(nameof(source), "Unknown reference mutation owner kind.");
        }
    }

    private static void ValidateCapturedMutationSource(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation)
    {
        if (mutation.EntityBits != source.EntityBits)
        {
            throw new InvalidOperationException(
                "Captured reference mutation belongs to a different entity than its source owner.");
        }
        ulong expectedRequiredOwner = source.OwnerKind == ScriptReferenceOwnerKind.Reference
            ? source.TableOwnerId
            : 0;
        if (mutation.RequiredTableOwnerId != expectedRequiredOwner)
        {
            throw new InvalidOperationException(
                "Captured reference mutation table-owner constraint does not match its source owner.");
        }
        if (source.OwnerKind == ScriptReferenceOwnerKind.Reference &&
            mutation.ExternalTableOwnerId != 0 &&
            mutation.ExternalTableOwnerId != source.TableOwnerId)
        {
            throw new InvalidOperationException(
                "Captured reference mutation targets a different table owner than its reference source.");
        }
    }

    private static void ValidateMutationResult(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        ScriptReferenceMutationResult result)
    {
        if (result.Adopted is null ||
            result.Adopted.Length != mutation.Nodes.Length ||
            result.Token.NodeCount != checked((uint)mutation.Nodes.Length))
        {
            throw new InvalidOperationException(
                $"Native reference mutation returned {result.Adopted?.Length ?? -1} identities and token count {result.Token.NodeCount} for {mutation.Nodes.Length} local nodes.");
        }
        ScriptReferenceMutationToken token = result.Token;
        if (token.SourceOwnerKind != source.OwnerKind ||
            token.SourceOwnerTypeId != source.OwnerTypeId ||
            token.SourceReferenceId != source.ReferenceId)
        {
            throw new InvalidOperationException(
                "Native reference mutation token does not identify the exact source owner.");
        }
        if (token.Flags is not 0 and not MutationFlagCreatedTable and not MutationFlagNoTable)
        {
            throw new InvalidOperationException("Native reference mutation token contains invalid flags.");
        }
        if ((token.Flags & MutationFlagCreatedTable) != 0 &&
            (source.OwnerKind != ScriptReferenceOwnerKind.Script ||
             mutation.Nodes.Length == 0 ||
             mutation.ExternalTableOwnerId != 0))
        {
            throw new InvalidOperationException("Native reference mutation returned an invalid created-table token.");
        }
        bool noTable = (token.Flags & MutationFlagNoTable) != 0;
        if (noTable)
        {
            if (source.OwnerKind != ScriptReferenceOwnerKind.Script ||
                mutation.Nodes.Length != 0 ||
                mutation.ExternalTableOwnerId != 0 ||
                token.TableOwnerId == 0 ||
                token.PostRevision == 0 ||
                token.FirstReferenceId != 0)
            {
                throw new InvalidOperationException("Native reference mutation returned an invalid no-table token.");
            }
        }
        else if (token.TableOwnerId == 0 || token.PostRevision == 0)
        {
            throw new InvalidOperationException("Native reference mutation returned an incomplete table token.");
        }
        if (source.OwnerKind == ScriptReferenceOwnerKind.Reference &&
            token.TableOwnerId != source.TableOwnerId)
        {
            throw new InvalidOperationException(
                "Native reference mutation returned a different owner than the attached reference source.");
        }
        if (mutation.ExternalTableOwnerId != 0 &&
            token.TableOwnerId != mutation.ExternalTableOwnerId)
        {
            throw new InvalidOperationException(
                "Native reference mutation returned a different owner than an attached replacement edge.");
        }
        if (mutation.Nodes.Length == 0)
        {
            if (token.FirstReferenceId != 0)
                throw new InvalidOperationException("Native zero-node mutation returned a first adopted RID.");
            return;
        }
        if (token.FirstReferenceId == 0 ||
            token.FirstReferenceId > ReferenceAttachment.MaxReferenceId ||
            checked(token.FirstReferenceId + token.NodeCount - 1UL) > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException("Native reference mutation returned an invalid adopted RID range.");
        }

        var referenceIds = new HashSet<ulong>();
        var references = new HashSet<IAcaciaReferenceObject>(ReferenceEqualityComparer.Instance);
        for (int index = 0; index < mutation.Nodes.Length; index++)
        {
            ScriptReferenceCapturedMutationNode node = mutation.Nodes[index];
            ScriptReferenceAdoptedIdentity identity = result.Adopted[index];
            ulong expectedReferenceId = checked(token.FirstReferenceId + (ulong)index);
            if (node.LocalReferenceId != index + 1 ||
                !node.Reference.AcaciaReferenceAttachment.IsDetached ||
                !references.Add(node.Reference) ||
                identity.TableOwnerId != token.TableOwnerId ||
                identity.ReferenceId != expectedReferenceId ||
                identity.ReferenceId == 0 ||
                identity.ReferenceId > ReferenceAttachment.MaxReferenceId ||
                identity.ConcreteTypeId != node.ConcreteTypeId ||
                identity.LayoutId == 0 ||
                !referenceIds.Add(identity.ReferenceId))
            {
                throw new InvalidOperationException(
                    $"Native reference mutation returned an invalid identity for local node {node.LocalReferenceId}.");
            }
        }
    }

    private static void ValidateResolvedView(
        ScriptReferenceResolveRequest request,
        ScriptReferenceResolvedView view)
    {
        if (view.TableOwnerId == 0 ||
            view.ReferenceId == 0 ||
            view.ReferenceId > ReferenceAttachment.MaxReferenceId ||
            view.ConcreteTypeId == 0 ||
            view.LayoutId == 0 ||
            string.IsNullOrWhiteSpace(view.CanonicalTypeName))
        {
            throw new InvalidOperationException(
                "Native script reference resolution returned an incomplete non-null identity.");
        }
        if (view.ReferenceId != request.TargetReferenceId)
        {
            throw new InvalidOperationException(
                $"Native script reference resolution returned RID {view.ReferenceId}, but RID {request.TargetReferenceId} was requested.");
        }
        if (request.SourceOwnerKind == ScriptReferenceOwnerKind.Reference &&
            view.TableOwnerId != request.SourceTableOwnerId)
        {
            throw new InvalidOperationException(
                "Native script reference resolution returned a target from a different reference table owner.");
        }
    }

    private static IAcaciaReferenceObject ResolveExistingHandle(
        ulong entityBits,
        ScriptReferenceResolvedView view,
        ulong handleValue)
    {
        object? target;
        try
        {
            target = ManagedGCHandle.FromIntPtr(ToHandlePointer(handleValue)).Target;
        }
        catch (Exception error) when (error is ArgumentException or InvalidOperationException)
        {
            throw new InvalidOperationException(
                $"Native script reference RID {view.ReferenceId} returned an invalid managed GC handle.",
                error);
        }

        if (target is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                $"Native script reference RID {view.ReferenceId} returned a GC handle whose target does not implement {nameof(IAcaciaReferenceObject)}.");
        }
        RequireExactAttachment(reference, entityBits, view, ReferenceAttachmentState.Attached);
        return reference;
    }

    private static void RequireExactAttachment(
        IAcaciaReferenceObject reference,
        ulong entityBits,
        ScriptReferenceResolvedView view,
        ReferenceAttachmentState expectedState)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        if (attachment.State != expectedState ||
            attachment.EntityBits != entityBits ||
            attachment.TableOwnerId != view.TableOwnerId ||
            attachment.ReferenceId != view.ReferenceId ||
            attachment.TypeId != view.ConcreteTypeId ||
            attachment.LayoutId != view.LayoutId)
        {
            throw new InvalidOperationException(
                $"Managed reference object attachment does not exactly match native RID {view.ReferenceId} in table owner {view.TableOwnerId}.");
        }
    }

    private static void RequireExactAttachment(
        IAcaciaReferenceObject reference,
        ulong entityBits,
        ScriptReferenceAdoptedIdentity identity,
        ReferenceAttachmentState expectedState)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        if (attachment.State != expectedState ||
            attachment.EntityBits != entityBits ||
            attachment.TableOwnerId != identity.TableOwnerId ||
            attachment.ReferenceId != identity.ReferenceId ||
            attachment.TypeId != identity.ConcreteTypeId ||
            attachment.LayoutId != identity.LayoutId)
        {
            throw new InvalidOperationException(
                $"Managed reference object attachment does not exactly match adopted RID {identity.ReferenceId} in table owner {identity.TableOwnerId}.");
        }
    }

    private static void InvalidateCandidate(
        IAcaciaReferenceObject candidate,
        ulong entityBits,
        ScriptReferenceResolvedView view)
    {
        candidate.InvalidateAcaciaReference(
            entityBits,
            view.TableOwnerId,
            view.ReferenceId,
            view.ConcreteTypeId,
            view.LayoutId);
        RequireExactAttachment(candidate, entityBits, view, ReferenceAttachmentState.Collected);
    }

    private static void InvalidateAdoptedReference(
        IAcaciaReferenceObject reference,
        ulong entityBits,
        ScriptReferenceAdoptedIdentity identity)
    {
        reference.InvalidateAcaciaReference(
            entityBits,
            identity.TableOwnerId,
            identity.ReferenceId,
            identity.ConcreteTypeId,
            identity.LayoutId);
        RequireExactAttachment(reference, entityBits, identity, ReferenceAttachmentState.Collected);
    }

    internal static void DrainCollected(
        ulong entityBits,
        IReadOnlyList<ScriptReferenceCollectedIdentity> collected) =>
        _ = DrainCollectedCore(entityBits, collected);

    private static HashSet<ulong> DrainCollectedCore(
        ulong entityBits,
        IReadOnlyList<ScriptReferenceCollectedIdentity> collected)
    {
        RequireScriptThread();
        var drainedHandles = new HashSet<ulong>();
        var errors = new List<Exception>();
        foreach (ScriptReferenceCollectedIdentity identity in collected)
        {
            bool identityValid = identity.TableOwnerId != 0 &&
                identity.ReferenceId != 0 &&
                identity.ReferenceId <= ReferenceAttachment.MaxReferenceId &&
                identity.ConcreteTypeId != 0 &&
                identity.LayoutId != 0;
            if (!identityValid)
            {
                errors.Add(new InvalidOperationException(
                    "Native reference collection returned an incomplete exact identity."));
            }
            if (identity.GcHandle == 0)
                continue;
            if (!drainedHandles.Add(identity.GcHandle))
            {
                errors.Add(new InvalidOperationException(
                    $"Native reference collection returned duplicate GC handle 0x{identity.GcHandle:X16}."));
                continue;
            }

            ManagedGCHandle handle;
            try
            {
                handle = ManagedGCHandle.FromIntPtr(ToHandlePointer(identity.GcHandle));
            }
            catch (Exception error)
            {
                errors.Add(new InvalidOperationException(
                    $"Collected RID {identity.ReferenceId} returned an invalid managed GC handle.",
                    error));
                continue;
            }

            try
            {
                object? target = handle.Target;
                if (target is not IAcaciaReferenceObject reference)
                {
                    errors.Add(new InvalidOperationException(
                        $"Collected RID {identity.ReferenceId} returned a handle whose target is not a woven reference object."));
                    continue;
                }
                if (!identityValid)
                    continue;
                var adopted = new ScriptReferenceAdoptedIdentity(
                    identity.TableOwnerId,
                    identity.ReferenceId,
                    identity.ConcreteTypeId,
                    identity.LayoutId);
                RequireExactAttachment(reference, entityBits, adopted, ReferenceAttachmentState.Attached);
                InvalidateAdoptedReference(reference, entityBits, adopted);
            }
            catch (Exception error)
            {
                errors.Add(error);
            }
            finally
            {
                try
                {
                    handle.Free();
                }
                catch (Exception error)
                {
                    errors.Add(error);
                }
            }
        }
        if (errors.Count != 0)
            throw new AggregateException("Managed reference collection drainage failed.", errors);
        return drainedHandles;
    }

    private static void WarnMissingFactoryOnce(ulong typeId, string canonicalTypeName)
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

    internal static InvalidOperationException NativeFailure(
        string operation,
        StatusCode status,
        string? detail = null)
    {
        string reason = status switch
        {
            StatusCode.EntityDead => "the source entity is dead",
            StatusCode.ComponentNotFound => "the entity has no script reference table",
            StatusCode.ScriptNotFound => "the source script is not attached",
            StatusCode.InvalidArgument => "the native request was invalid",
            StatusCode.InternalError => "the native reference runtime failed internally",
            StatusCode.ReferenceNotFound => "the target RID does not exist",
            StatusCode.ReferenceOwnerMismatch => "the source table owner identity is stale or foreign",
            StatusCode.ReferenceContractMismatch => "the target does not implement the field's declared reference contract",
            StatusCode.ReferenceTypeMismatch => "the concrete reference type does not match the native entry",
            StatusCode.ReferenceLayoutMismatch => "the reference layout does not match the native entry",
            _ => $"native returned unexpected status {status}",
        };
        string message = $"Script reference {operation} failed because {reason} ({status}).";
        if (!string.IsNullOrWhiteSpace(detail))
            message += $" Native detail: {detail}";
        return new InvalidOperationException(message);
    }

    private static ulong ToHandleValue(ManagedGCHandle handle)
    {
        IntPtr pointer = ManagedGCHandle.ToIntPtr(handle);
        return IntPtr.Size == 8
            ? unchecked((ulong)pointer.ToInt64())
            : unchecked((uint)pointer.ToInt32());
    }

    private static IntPtr ToHandlePointer(ulong handleValue)
    {
        if (IntPtr.Size == 8)
            return new IntPtr(unchecked((long)handleValue));
        if (handleValue > uint.MaxValue)
            throw new InvalidOperationException("A native GC handle does not fit the current process pointer size.");
        return new IntPtr(unchecked((int)(uint)handleValue));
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

    internal static void SetNativeBridgeForTests(IScriptReferenceNativeBridge nativeBridge)
    {
        ArgumentNullException.ThrowIfNull(nativeBridge);
        lock (Gate)
            NativeBridge = nativeBridge;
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
            FixedBlobCaches = new ConditionalWeakTable<IAcaciaReferenceObject, FixedBlobCache>();
            if (resetTestSeams)
            {
                NativeBridge = FfiScriptReferenceNativeBridge.Instance;
                WarningSink = static message => Debug.LogWarningAlways(message, "ScriptReference");
            }
        }
    }
}
