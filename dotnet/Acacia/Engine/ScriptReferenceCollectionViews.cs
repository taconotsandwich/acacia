using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal enum ScriptReferenceCollectionViewKind : byte
{
    List,
    Dictionary,
    HashSet,
}

internal static partial class ScriptReferenceCollectionViewRegistry
{
    private static readonly ConditionalWeakTable<IAcaciaReferenceObject, SourceViews> Sources = new();

    internal static AcaciaScriptList<T> CreateList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        List<T>? managedScratch)
    {
        ScriptCollectionCodec<T> codec = CreateRoleCodec(
            elementTag,
            encodeElement,
            decodeElement,
            isHashRole: false);
        return GetSource(source).GetOrCreate<AcaciaScriptList<T>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.List,
            typeof(T),
            secondaryType: null,
            elementTag,
            secondaryTag: 0,
            encodeElement,
            decodeElement,
            secondaryEncode: null,
            secondaryDecode: null,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateList(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    codec);
                return new RegisteredView(
                    new AcaciaScriptList<T>(backend, fieldId, fieldName, codec),
                    backend);
            });
    }

    internal static AcaciaScriptList<T> CreateReferenceAggregateList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        List<T>? managedScratch)
    {
        ScriptCollectionCodec<T> codec =
            AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                encodeElement,
                decodeElement,
                isHashRole: false);
        return GetSource(source).GetOrCreate<AcaciaScriptList<T>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.List,
            typeof(T),
            secondaryType: null,
            ScriptReferenceWireEncoding.DynamicTagAggregate,
            secondaryTag: 0,
            encodeElement,
            decodeElement,
            secondaryEncode: null,
            secondaryDecode: null,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateList(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    codec);
                return new RegisteredView(
                    new AcaciaScriptList<T>(backend, fieldId, fieldName, codec),
                    backend);
            });
    }

    internal static AcaciaScriptDictionary<TKey, TValue> CreateDictionary<TKey, TValue>(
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
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateRoleCodec(
            keyTag,
            encodeKey,
            decodeKey,
            isHashRole: true);
        ScriptCollectionCodec<TValue> valueCodec = CreateRoleCodec(
            valueTag,
            encodeValue,
            decodeValue,
            isHashRole: false);
        return GetSource(source).GetOrCreate<AcaciaScriptDictionary<TKey, TValue>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.Dictionary,
            typeof(TKey),
            typeof(TValue),
            keyTag,
            valueTag,
            encodeKey,
            decodeKey,
            encodeValue,
            decodeValue,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateDictionary(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    keyCodec,
                    valueCodec);
                return new RegisteredView(
                    new AcaciaScriptDictionary<TKey, TValue>(
                        backend,
                        fieldId,
                        fieldName,
                        keyCodec,
                        valueCodec),
                    backend);
            });
    }

    internal static AcaciaScriptDictionary<TKey, TValue>
        CreateReferenceAggregateDictionaryValue<TKey, TValue>(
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
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateRoleCodec(
            keyTag,
            encodeKey,
            decodeKey,
            isHashRole: true);
        ScriptCollectionCodec<TValue> valueCodec =
            AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                encodeValue,
                decodeValue,
                isHashRole: false);
        return GetSource(source).GetOrCreate<AcaciaScriptDictionary<TKey, TValue>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.Dictionary,
            typeof(TKey),
            typeof(TValue),
            keyTag,
            ScriptReferenceWireEncoding.DynamicTagAggregate,
            encodeKey,
            decodeKey,
            encodeValue,
            decodeValue,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateDictionary(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    keyCodec,
                    valueCodec);
                return new RegisteredView(
                    new AcaciaScriptDictionary<TKey, TValue>(
                        backend,
                        fieldId,
                        fieldName,
                        keyCodec,
                        valueCodec),
                    backend);
            });
    }

    internal static AcaciaScriptHashSet<T> CreateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        HashSet<T>? managedScratch)
    {
        ScriptCollectionCodec<T> codec = CreateRoleCodec(
            elementTag,
            encodeElement,
            decodeElement,
            isHashRole: true);
        return GetSource(source).GetOrCreate<AcaciaScriptHashSet<T>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.HashSet,
            typeof(T),
            secondaryType: null,
            elementTag,
            secondaryTag: 0,
            encodeElement,
            decodeElement,
            secondaryEncode: null,
            secondaryDecode: null,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateHashSet(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    codec);
                return new RegisteredView(
                    new AcaciaScriptHashSet<T>(backend, fieldId, fieldName, codec),
                    backend);
            });
    }

    internal static AcaciaScriptHashSet<T> CreateReferenceAggregateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        HashSet<T>? managedScratch)
    {
        ScriptCollectionCodec<T> codec =
            AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                encodeElement,
                decodeElement,
                isHashRole: true);
        return GetSource(source).GetOrCreate<AcaciaScriptHashSet<T>>(
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.HashSet,
            typeof(T),
            secondaryType: null,
            ScriptReferenceWireEncoding.DynamicTagAggregate,
            secondaryTag: 0,
            encodeElement,
            decodeElement,
            secondaryEncode: null,
            secondaryDecode: null,
            () =>
            {
                var backend = ScriptReferenceDualModeCollectionStorageBackend.CreateHashSet(
                    source,
                    fieldId,
                    fieldName,
                    managedScratch,
                    codec);
                return new RegisteredView(
                    new AcaciaScriptHashSet<T>(backend, fieldId, fieldName, codec),
                    backend);
            });
    }

    internal static void WriteList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view,
        List<T>? value)
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.List,
                typeof(T),
                secondaryType: null,
                view)
            .Backend.ReplaceWholeList(value);

    internal static void WriteDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view,
        Dictionary<TKey, TValue>? value)
        where TKey : notnull
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.Dictionary,
                typeof(TKey),
                typeof(TValue),
                view)
            .Backend.ReplaceWholeDictionary(value);
}
