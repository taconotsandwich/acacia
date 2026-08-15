using System.ComponentModel;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Serialization;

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
public static partial class ScriptReferenceRuntime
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
}
