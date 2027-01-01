using System.Runtime.CompilerServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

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
        List<T>? managedScratch
    )
    {
        ScriptCollectionCodec<T> codec = CreateRoleCodec(elementTag, encodeElement, decodeElement, isHashRole: false);
        return GetSource(source)
            .GetOrCreate<AcaciaScriptList<T>>(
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
                        codec
                    );
                    return new RegisteredView(new AcaciaScriptList<T>(backend, fieldId, fieldName, codec), backend);
                }
            );
    }

    internal static AcaciaScriptList<T> CreateReferenceAggregateList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        List<T>? managedScratch
    )
    {
        ScriptCollectionCodec<T> codec = AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
            encodeElement,
            decodeElement,
            isHashRole: false
        );
        return GetSource(source)
            .GetOrCreate<AcaciaScriptList<T>>(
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
                        codec
                    );
                    return new RegisteredView(new AcaciaScriptList<T>(backend, fieldId, fieldName, codec), backend);
                }
            );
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
        Dictionary<TKey, TValue>? managedScratch
    )
        where TKey : notnull
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true);
        ScriptCollectionCodec<TValue> valueCodec = CreateRoleCodec(
            valueTag,
            encodeValue,
            decodeValue,
            isHashRole: false
        );
        return GetSource(source)
            .GetOrCreate<AcaciaScriptDictionary<TKey, TValue>>(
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
                        valueCodec
                    );
                    return new RegisteredView(
                        new AcaciaScriptDictionary<TKey, TValue>(backend, fieldId, fieldName, keyCodec, valueCodec),
                        backend
                    );
                }
            );
    }

    internal static AcaciaScriptDictionary<TKey, TValue> CreateReferenceAggregateDictionaryValue<TKey, TValue>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        AcaciaReferenceValueEncoder<TValue> encodeValue,
        AcaciaReferenceAggregateDecoder<TValue> decodeValue,
        Dictionary<TKey, TValue>? managedScratch
    )
        where TKey : notnull
    {
        ScriptCollectionCodec<TKey> keyCodec = CreateRoleCodec(keyTag, encodeKey, decodeKey, isHashRole: true);
        ScriptCollectionCodec<TValue> valueCodec = AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
            encodeValue,
            decodeValue,
            isHashRole: false
        );
        return GetSource(source)
            .GetOrCreate<AcaciaScriptDictionary<TKey, TValue>>(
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
                        valueCodec
                    );
                    return new RegisteredView(
                        new AcaciaScriptDictionary<TKey, TValue>(backend, fieldId, fieldName, keyCodec, valueCodec),
                        backend
                    );
                }
            );
    }

    internal static AcaciaScriptHashSet<T> CreateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        byte elementTag,
        Func<T, byte[]>? encodeElement,
        Func<byte[], T>? decodeElement,
        HashSet<T>? managedScratch
    )
    {
        ScriptCollectionCodec<T> codec = CreateRoleCodec(elementTag, encodeElement, decodeElement, isHashRole: true);
        return GetSource(source)
            .GetOrCreate<AcaciaScriptHashSet<T>>(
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
                        codec
                    );
                    return new RegisteredView(new AcaciaScriptHashSet<T>(backend, fieldId, fieldName, codec), backend);
                }
            );
    }

    internal static AcaciaScriptHashSet<T> CreateReferenceAggregateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        AcaciaReferenceValueEncoder<T> encodeElement,
        AcaciaReferenceAggregateDecoder<T> decodeElement,
        HashSet<T>? managedScratch
    )
    {
        ScriptCollectionCodec<T> codec = AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
            encodeElement,
            decodeElement,
            isHashRole: true
        );
        return GetSource(source)
            .GetOrCreate<AcaciaScriptHashSet<T>>(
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
                        codec
                    );
                    return new RegisteredView(new AcaciaScriptHashSet<T>(backend, fieldId, fieldName, codec), backend);
                }
            );
    }

    internal static void WriteList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view,
        List<T>? value
    ) =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.List, typeof(T), secondaryType: null, view)
            .Backend.ReplaceWholeList(value);

    internal static void WriteDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view,
        Dictionary<TKey, TValue>? value
    )
        where TKey : notnull =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.Dictionary, typeof(TKey), typeof(TValue), view)
            .Backend.ReplaceWholeDictionary(value);

    internal static void WriteHashSet<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view,
        HashSet<T>? value
    ) =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.HashSet, typeof(T), secondaryType: null, view)
            .Backend.ReplaceWholeHashSet(value);

    internal static List<T>? GetDetachedList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view
    ) =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.List, typeof(T), secondaryType: null, view)
            .Backend.GetDetachedScratch<List<T>>();

    internal static Dictionary<TKey, TValue>? GetDetachedDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view
    )
        where TKey : notnull =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.Dictionary, typeof(TKey), typeof(TValue), view)
            .Backend.GetDetachedScratch<Dictionary<TKey, TValue>>();

    internal static HashSet<T>? GetDetachedHashSet<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view
    ) =>
        RequireView(source, fieldName, ScriptReferenceCollectionViewKind.HashSet, typeof(T), secondaryType: null, view)
            .Backend.GetDetachedScratch<HashSet<T>>();

    internal static void ClearScratch(IAcaciaReferenceObject source)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (!Sources.TryGetValue(source, out SourceViews? views))
            return;
        views.ClearScratch();
    }

    private static SourceViews GetSource(IAcaciaReferenceObject source)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (source.AcaciaReferenceAttachment.IsCollected)
            throw Collected(source.AcaciaReferenceAttachment);
        return Sources.GetValue(source, static key => new SourceViews(key));
    }

    private static RegisteredView RequireView(
        IAcaciaReferenceObject source,
        string fieldName,
        ScriptReferenceCollectionViewKind kind,
        Type primaryType,
        Type? secondaryType,
        object view
    )
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        ArgumentNullException.ThrowIfNull(view);
        if (!Sources.TryGetValue(source, out SourceViews? views))
            throw new InvalidOperationException(
                "The serialized reference collection view is not registered for its source object."
            );
        return views.Require(fieldName, kind, primaryType, secondaryType, view);
    }

    private static ScriptCollectionCodec<T> CreateRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole
    ) =>
        tag == ScriptReferenceWireEncoding.FixedTagReferenceRid
            ? encode is null && decode is null
                ? ScriptCollectionCodec<T>.CreateReferenceRid()
                : throw new InvalidOperationException(
                    "A direct RID collection role cannot carry aggregate codec delegates."
                )
            : AcaciaScript.CreateCollectionRoleCodec(tag, encode, decode, isHashRole);

    private static InvalidOperationException Collected(ReferenceAttachment attachment) =>
        new($"Collected RID {attachment.ReferenceId.Value} cannot expose serialized collection views.");

    private sealed class SourceViews
    {
        private readonly IAcaciaReferenceObject _source;
        private readonly Dictionary<string, RegisteredField> _fields = new(StringComparer.Ordinal);

        internal SourceViews(IAcaciaReferenceObject source) => _source = source;

        internal TView GetOrCreate<TView>(
            uint fieldId,
            string fieldName,
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType,
            byte primaryTag,
            byte secondaryTag,
            Delegate? primaryEncode,
            Delegate? primaryDecode,
            Delegate? secondaryEncode,
            Delegate? secondaryDecode,
            Func<RegisteredView> create
        )
            where TView : class
        {
            if (fieldId == 0)
                throw new ArgumentOutOfRangeException(nameof(fieldId));
            ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
            lock (_fields)
            {
                if (_fields.TryGetValue(fieldName, out RegisteredField? existing))
                {
                    existing.Validate(
                        fieldId,
                        fieldName,
                        kind,
                        primaryType,
                        secondaryType,
                        primaryTag,
                        secondaryTag,
                        primaryEncode,
                        primaryDecode,
                        secondaryEncode,
                        secondaryDecode
                    );
                    return existing.View.View as TView ?? throw Collision(fieldName);
                }
                ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
                if (attachment.IsCollected)
                    throw new InvalidOperationException(
                        $"Collected RID {attachment.ReferenceId.Value} cannot create serialized collection views."
                    );
                RegisteredView view = create();
                if (_source.AcaciaReferenceAttachment != attachment)
                {
                    throw new InvalidOperationException(
                        "Reference attachment changed while creating a serialized collection view."
                    );
                }
                _fields.Add(
                    fieldName,
                    new RegisteredField(
                        fieldId,
                        fieldName,
                        kind,
                        primaryType,
                        secondaryType,
                        primaryTag,
                        secondaryTag,
                        primaryEncode,
                        primaryDecode,
                        secondaryEncode,
                        secondaryDecode,
                        view
                    )
                );
                return (TView)view.View;
            }
        }

        internal RegisteredView Require(
            string fieldName,
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType,
            object view
        )
        {
            lock (_fields)
            {
                if (!_fields.TryGetValue(fieldName, out RegisteredField? field))
                    throw new InvalidOperationException(
                        $"Serialized collection field '{fieldName}' has no cached view."
                    );
                field.ValidateRole(kind, primaryType, secondaryType);
                if (!ReferenceEquals(field.View.View, view))
                    throw new InvalidOperationException(
                        $"Serialized collection field '{fieldName}' was supplied a foreign cached view."
                    );
                return field.View;
            }
        }

        internal void ClearScratch()
        {
            ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
            if (!attachment.IsAttached)
            {
                throw new InvalidOperationException(
                    "Serialized collection scratch can only be cleared after attachment; source state is "
                        + $"{attachment.State}."
                );
            }
            lock (_fields)
            {
                foreach (RegisteredField field in _fields.Values)
                    field.View.Backend.ClearScratchAfterAttachment();
            }
        }

        private static InvalidOperationException Collision(string fieldName) =>
            new($"Serialized collection field '{fieldName}' was registered with a colliding managed view type.");
    }

    private sealed class RegisteredField
    {
        internal uint FieldId { get; }
        internal string FieldName { get; }
        internal ScriptReferenceCollectionViewKind Kind { get; }
        internal Type PrimaryType { get; }
        internal Type? SecondaryType { get; }
        internal byte PrimaryTag { get; }
        internal byte SecondaryTag { get; }
        internal Delegate? PrimaryEncode { get; }
        internal Delegate? PrimaryDecode { get; }
        internal Delegate? SecondaryEncode { get; }
        internal Delegate? SecondaryDecode { get; }
        internal RegisteredView View { get; }

        internal RegisteredField(
            uint fieldId,
            string fieldName,
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType,
            byte primaryTag,
            byte secondaryTag,
            Delegate? primaryEncode,
            Delegate? primaryDecode,
            Delegate? secondaryEncode,
            Delegate? secondaryDecode,
            RegisteredView view
        )
        {
            FieldId = fieldId;
            FieldName = fieldName;
            Kind = kind;
            PrimaryType = primaryType;
            SecondaryType = secondaryType;
            PrimaryTag = primaryTag;
            SecondaryTag = secondaryTag;
            PrimaryEncode = primaryEncode;
            PrimaryDecode = primaryDecode;
            SecondaryEncode = secondaryEncode;
            SecondaryDecode = secondaryDecode;
            View = view;
        }

        internal void Validate(
            uint fieldId,
            string fieldName,
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType,
            byte primaryTag,
            byte secondaryTag,
            Delegate? primaryEncode,
            Delegate? primaryDecode,
            Delegate? secondaryEncode,
            Delegate? secondaryDecode
        )
        {
            if (
                FieldId != fieldId
                || !string.Equals(FieldName, fieldName, StringComparison.Ordinal)
                || Kind != kind
                || PrimaryType != primaryType
                || SecondaryType != secondaryType
                || PrimaryTag != primaryTag
                || SecondaryTag != secondaryTag
                || !Equals(PrimaryEncode, primaryEncode)
                || !Equals(PrimaryDecode, primaryDecode)
                || !Equals(SecondaryEncode, secondaryEncode)
                || !Equals(SecondaryDecode, secondaryDecode)
            )
            {
                throw new InvalidOperationException(
                    "A serialized reference collection field was registered with colliding role, type, tag, or codec "
                        + "metadata."
                );
            }
        }

        internal void ValidateRole(ScriptReferenceCollectionViewKind kind, Type primaryType, Type? secondaryType)
        {
            if (Kind != kind || PrimaryType != primaryType || SecondaryType != secondaryType)
            {
                throw new InvalidOperationException(
                    "A serialized reference collection field was used with a colliding role or managed type."
                );
            }
        }
    }

    private sealed record RegisteredView(object View, ScriptReferenceDualModeCollectionStorageBackend Backend);
}
