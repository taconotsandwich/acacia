using System.Runtime.CompilerServices;

namespace Acacia.Engine;

internal enum ScriptReferenceCollectionViewKind : byte
{
    List,
    Dictionary,
    HashSet,
}

internal static class ScriptReferenceCollectionViewRegistry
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

    internal static void WriteHashSet<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view,
        HashSet<T>? value)
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.HashSet,
                typeof(T),
                secondaryType: null,
                view)
            .Backend.ReplaceWholeHashSet(value);

    internal static List<T>? GetDetachedList<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptList<T> view)
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.List,
                typeof(T),
                secondaryType: null,
                view)
            .Backend.GetDetachedScratch<List<T>>();

    internal static Dictionary<TKey, TValue>? GetDetachedDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptDictionary<TKey, TValue> view)
        where TKey : notnull
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.Dictionary,
                typeof(TKey),
                typeof(TValue),
                view)
            .Backend.GetDetachedScratch<Dictionary<TKey, TValue>>();

    internal static HashSet<T>? GetDetachedHashSet<T>(
        IAcaciaReferenceObject source,
        string fieldName,
        AcaciaScriptHashSet<T> view)
        => RequireView(
                source,
                fieldName,
                ScriptReferenceCollectionViewKind.HashSet,
                typeof(T),
                secondaryType: null,
                view)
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
        object view)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        ArgumentNullException.ThrowIfNull(view);
        if (!Sources.TryGetValue(source, out SourceViews? views))
            throw new InvalidOperationException("The serialized reference collection view is not registered for its source object.");
        return views.Require(fieldName, kind, primaryType, secondaryType, view);
    }

    private static ScriptCollectionCodec<T> CreateRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole)
        => tag == ScriptReferenceWireEncoding.FixedTagReferenceRid
            ? encode is null && decode is null
                ? ScriptCollectionCodec<T>.CreateReferenceRid()
                : throw new InvalidOperationException(
                    "A direct RID collection role cannot carry aggregate codec delegates.")
            : AcaciaScript.CreateCollectionRoleCodec(tag, encode, decode, isHashRole);

    private static InvalidOperationException Collected(ReferenceAttachment attachment)
        => new($"Collected RID {attachment.ReferenceId} cannot expose serialized collection views.");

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
            Func<RegisteredView> create)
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
                        secondaryDecode);
                    return existing.View.View as TView ?? throw Collision(fieldName);
                }
                ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
                if (attachment.IsCollected)
                    throw new InvalidOperationException($"Collected RID {attachment.ReferenceId} cannot create serialized collection views.");
                RegisteredView view = create();
                if (_source.AcaciaReferenceAttachment != attachment)
                {
                    throw new InvalidOperationException(
                        "Reference attachment changed while creating a serialized collection view.");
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
                        view));
                return (TView)view.View;
            }
        }

        internal RegisteredView Require(
            string fieldName,
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType,
            object view)
        {
            lock (_fields)
            {
                if (!_fields.TryGetValue(fieldName, out RegisteredField? field))
                    throw new InvalidOperationException($"Serialized collection field '{fieldName}' has no cached view.");
                field.ValidateRole(kind, primaryType, secondaryType);
                if (!ReferenceEquals(field.View.View, view))
                    throw new InvalidOperationException($"Serialized collection field '{fieldName}' was supplied a foreign cached view.");
                return field.View;
            }
        }

        internal void ClearScratch()
        {
            ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
            if (!attachment.IsAttached)
            {
                throw new InvalidOperationException(
                    $"Serialized collection scratch can only be cleared after attachment; source state is {attachment.State}.");
            }
            lock (_fields)
            {
                foreach (RegisteredField field in _fields.Values)
                    field.View.Backend.ClearScratchAfterAttachment();
            }
        }

        private static InvalidOperationException Collision(string fieldName)
            => new($"Serialized collection field '{fieldName}' was registered with a colliding managed view type.");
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
            RegisteredView view)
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
            Delegate? secondaryDecode)
        {
            if (FieldId != fieldId ||
                !string.Equals(FieldName, fieldName, StringComparison.Ordinal) ||
                Kind != kind ||
                PrimaryType != primaryType ||
                SecondaryType != secondaryType ||
                PrimaryTag != primaryTag ||
                SecondaryTag != secondaryTag ||
                !Equals(PrimaryEncode, primaryEncode) ||
                !Equals(PrimaryDecode, primaryDecode) ||
                !Equals(SecondaryEncode, secondaryEncode) ||
                !Equals(SecondaryDecode, secondaryDecode))
            {
                throw new InvalidOperationException(
                    "A serialized reference collection field was registered with colliding role, type, tag, or codec metadata.");
            }
        }

        internal void ValidateRole(
            ScriptReferenceCollectionViewKind kind,
            Type primaryType,
            Type? secondaryType)
        {
            if (Kind != kind || PrimaryType != primaryType || SecondaryType != secondaryType)
            {
                throw new InvalidOperationException(
                    "A serialized reference collection field was used with a colliding role or managed type.");
            }
        }
    }

    private sealed record RegisteredView(
        object View,
        ScriptReferenceDualModeCollectionStorageBackend Backend);
}

internal sealed class ScriptReferenceDualModeCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private const ulong DetachedVersionMarker = 1UL << 63;

    private readonly IAcaciaReferenceObject _source;
    private readonly uint _fieldId;
    private readonly string _fieldName;
    private readonly ScriptReferenceCollectionViewKind _kind;
    private readonly Type _primaryType;
    private readonly Type? _secondaryType;
    private readonly object _primaryCodec;
    private readonly object? _secondaryCodec;
    private readonly ScriptReferenceCollectionStorageBackend _attached;
    private object? _scratch;
    private ulong _detachedVersion = 1;
    private bool _scratchCleared;

    private ScriptReferenceDualModeCollectionStorageBackend(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        ScriptReferenceCollectionViewKind kind,
        Type primaryType,
        Type? secondaryType,
        object? scratch,
        object primaryCodec,
        object? secondaryCodec)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        _source = source;
        _fieldId = fieldId;
        _fieldName = fieldName;
        _kind = kind;
        _primaryType = primaryType;
        _secondaryType = secondaryType;
        _primaryCodec = primaryCodec;
        _secondaryCodec = secondaryCodec;
        _attached = ScriptReferenceCollectionStorageBackend.For(source);

        ReferenceAttachment attachment = source.AcaciaReferenceAttachment;
        if (attachment.IsCollected)
            throw new InvalidOperationException($"Collected RID {attachment.ReferenceId} cannot own a serialized collection view.");
        if (attachment.IsAttached)
        {
            _scratchCleared = true;
            _scratch = null;
        }
        else
        {
            _scratch = scratch;
        }
    }

    internal static ScriptReferenceDualModeCollectionStorageBackend CreateList<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        List<T>? scratch,
        ScriptCollectionCodec<T> codec)
        => new(
            source,
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.List,
            typeof(T),
            secondaryType: null,
            scratch,
            codec,
            secondaryCodec: null);

    internal static ScriptReferenceDualModeCollectionStorageBackend CreateDictionary<TKey, TValue>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        Dictionary<TKey, TValue>? scratch,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => new(
            source,
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.Dictionary,
            typeof(TKey),
            typeof(TValue),
            NormalizeDictionary(scratch, keyCodec),
            keyCodec,
            valueCodec);

    internal static ScriptReferenceDualModeCollectionStorageBackend CreateHashSet<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        HashSet<T>? scratch,
        ScriptCollectionCodec<T> codec)
        => new(
            source,
            fieldId,
            fieldName,
            ScriptReferenceCollectionViewKind.HashSet,
            typeof(T),
            secondaryType: null,
            NormalizeHashSet(scratch, codec),
            codec,
            secondaryCodec: null);

    public void RequireThread()
    {
        switch (State())
        {
            case ReferenceAttachmentState.Detached:
                RequireScratchAvailable();
                return;
            case ReferenceAttachmentState.Attached:
                _attached.RequireThread();
                return;
            case ReferenceAttachmentState.Collected:
                throw Collected();
            default:
                throw UnknownState();
        }
    }

    public ulong GetListVersion(uint fieldId, string fieldName)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireRole(fieldName, ScriptReferenceCollectionViewKind.List);
        return State() switch
        {
            ReferenceAttachmentState.Detached => DetachedVersion(),
            ReferenceAttachmentState.Attached => _attached.GetListVersion(fieldId, fieldName),
            ReferenceAttachmentState.Collected => throw Collected(),
            _ => throw UnknownState(),
        };
    }

    public int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.GetListCount(fieldId, fieldName, codec)
            : RequireListScratch<T>().Count;
    }

    public T GetListElement<T>(uint fieldId, string fieldName, int index, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.GetListElement(fieldId, fieldName, index, codec)
            : RequireListScratch<T>()[index];
    }

    public void SetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.SetListElement(fieldId, fieldName, index, value, codec);
            return;
        }
        RequireListScratch<T>()[index] = value;
        BumpVersion();
    }

    public void InsertListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.InsertListElement(fieldId, fieldName, index, value, codec);
            return;
        }
        List<T> list = RequireListScratch<T>();
        if (index == -1)
            list.Add(value);
        else
            list.Insert(index, value);
        BumpVersion();
    }

    public void RemoveListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.RemoveListElement(fieldId, fieldName, index, codec);
            return;
        }
        RequireListScratch<T>().RemoveAt(index);
        BumpVersion();
    }

    public void ReplaceList<T>(
        uint fieldId,
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.ReplaceList(fieldId, fieldName, values, codec);
            return;
        }
        List<T> list = RequireListScratch<T>();
        list.Clear();
        list.AddRange(values);
        BumpVersion();
    }

    public ulong GetHashCollectionVersion(uint fieldId, string fieldName)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireField(fieldName);
        return State() switch
        {
            ReferenceAttachmentState.Detached => DetachedVersion(),
            ReferenceAttachmentState.Attached => _attached.GetHashCollectionVersion(fieldId, fieldName),
            ReferenceAttachmentState.Collected => throw Collected(),
            _ => throw UnknownState(),
        };
    }

    public int GetDictionaryCount<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.GetDictionaryCount(fieldId, fieldName, keyCodec, valueCodec)
            : RequireDictionaryScratch<TKey, TValue>().Count;
    }

    public bool TryGetDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.TryGetDictionaryValue(fieldId, fieldName, keyCodec, valueCodec, key, out value);
        return RequireDictionaryScratch<TKey, TValue>().TryGetValue(key, out value!);
    }

    public DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            return _attached.UpsertDictionary(
                fieldId,
                fieldName,
                keyCodec,
                valueCodec,
                key,
                value,
                addOnly);
        }
        Dictionary<TKey, TValue> dictionary = RequireDictionaryScratch<TKey, TValue>();
        bool existed = dictionary.ContainsKey(key);
        if (existed && addOnly)
            return DictionaryWriteResult.AlreadyExists;
        dictionary[key] = value;
        BumpVersion();
        return existed ? DictionaryWriteResult.Replaced : DictionaryWriteResult.Inserted;
    }

    public bool RemoveDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.RemoveDictionaryValue(fieldId, fieldName, keyCodec, valueCodec, key);
        bool removed = RequireDictionaryScratch<TKey, TValue>().Remove(key);
        if (removed)
            BumpVersion();
        return removed;
    }

    public KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.GetDictionaryEntry(fieldId, fieldName, keyCodec, valueCodec, index);
        int current = 0;
        foreach (KeyValuePair<TKey, TValue> entry in RequireDictionaryScratch<TKey, TValue>())
        {
            if (current++ == index)
                return entry;
        }
        throw new ArgumentOutOfRangeException(nameof(index));
    }

    public void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.ClearDictionary(fieldId, fieldName, keyCodec, valueCodec);
            return;
        }
        RequireDictionaryScratch<TKey, TValue>().Clear();
        BumpVersion();
    }

    public int GetHashSetCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.GetHashSetCount(fieldId, fieldName, codec)
            : RequireHashSetScratch<T>().Count;
    }

    public bool HashSetContains<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec, T element)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.HashSetContains(fieldId, fieldName, codec, element)
            : RequireHashSetScratch<T>().Contains(element);
    }

    public bool AddHashSetElement<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec, T element)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.AddHashSetElement(fieldId, fieldName, codec, element);
        bool added = RequireHashSetScratch<T>().Add(element);
        if (added)
            BumpVersion();
        return added;
    }

    public bool RemoveHashSetElement<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec, T element)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.RemoveHashSetElement(fieldId, fieldName, codec, element);
        bool removed = RequireHashSetScratch<T>().Remove(element);
        if (removed)
            BumpVersion();
        return removed;
    }

    public T GetHashSetElement<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec, int index)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
            return _attached.GetHashSetElement(fieldId, fieldName, codec, index);
        int current = 0;
        foreach (T element in RequireHashSetScratch<T>())
        {
            if (current++ == index)
                return element;
        }
        throw new ArgumentOutOfRangeException(nameof(index));
    }

    public void ClearHashSet<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        if (State() == ReferenceAttachmentState.Attached)
        {
            _attached.ClearHashSet(fieldId, fieldName, codec);
            return;
        }
        RequireHashSetScratch<T>().Clear();
        BumpVersion();
    }

    internal void ReplaceWholeList<T>(List<T>? value)
    {
        RequireList<T>(_fieldName);
        switch (State())
        {
            case ReferenceAttachmentState.Detached:
                RequireScratchAvailable();
                _scratch = value;
                BumpVersion();
                return;
            case ReferenceAttachmentState.Attached:
                _attached.ReplaceWholeList(_fieldId, _fieldName, value, (ScriptCollectionCodec<T>)_primaryCodec);
                return;
            case ReferenceAttachmentState.Collected:
                throw Collected();
            default:
                throw UnknownState();
        }
    }

    internal void ReplaceWholeDictionary<TKey, TValue>(Dictionary<TKey, TValue>? value)
        where TKey : notnull
    {
        RequireDictionary<TKey, TValue>(_fieldName);
        var keyCodec = (ScriptCollectionCodec<TKey>)_primaryCodec;
        switch (State())
        {
            case ReferenceAttachmentState.Detached:
                RequireScratchAvailable();
                _scratch = NormalizeDictionary(value, keyCodec);
                BumpVersion();
                return;
            case ReferenceAttachmentState.Attached:
                _attached.ReplaceWholeDictionary(
                    _fieldId,
                    _fieldName,
                    value,
                    keyCodec,
                    (ScriptCollectionCodec<TValue>)_secondaryCodec!);
                return;
            case ReferenceAttachmentState.Collected:
                throw Collected();
            default:
                throw UnknownState();
        }
    }

    internal void ReplaceWholeHashSet<T>(HashSet<T>? value)
    {
        RequireHashSet<T>(_fieldName);
        switch (State())
        {
            case ReferenceAttachmentState.Detached:
                RequireScratchAvailable();
                _scratch = NormalizeHashSet(
                    value,
                    (ScriptCollectionCodec<T>)_primaryCodec);
                BumpVersion();
                return;
            case ReferenceAttachmentState.Attached:
                _attached.ReplaceWholeSet(
                    _fieldId,
                    _fieldName,
                    value,
                    (ScriptCollectionCodec<T>)_primaryCodec);
                return;
            case ReferenceAttachmentState.Collected:
                throw Collected();
            default:
                throw UnknownState();
        }
    }

    internal TCollection? GetDetachedScratch<TCollection>()
        where TCollection : class
    {
        if (State() != ReferenceAttachmentState.Detached)
        {
            throw new InvalidOperationException(
                "Serialized reference collection scratch can only be captured while its owner is detached.");
        }
        RequireScratchAvailable();
        if (_scratch is null)
            return null;
        return _scratch as TCollection ?? throw new InvalidOperationException(
            "Serialized reference collection scratch has a colliding managed type.");
    }

    internal void ClearScratchAfterAttachment()
    {
        if (State() != ReferenceAttachmentState.Attached)
        {
            throw new InvalidOperationException(
                "Serialized reference collection scratch can only be severed after owner attachment.");
        }
        _scratch = null;
        _scratchCleared = true;
        BumpVersion();
    }

    private ReferenceAttachmentState State() => _source.AcaciaReferenceAttachment.State;

    private ulong DetachedVersion()
    {
        RequireScratchAvailable();
        return DetachedVersionMarker | (_detachedVersion & ReferenceAttachment.MaxReferenceId);
    }

    private void BumpVersion()
    {
        _detachedVersion = (_detachedVersion + 1) & ReferenceAttachment.MaxReferenceId;
        if (_detachedVersion == 0)
            _detachedVersion = 1;
    }

    private void RequireScratchAvailable()
    {
        if (_scratchCleared)
            throw new InvalidOperationException("Serialized reference collection scratch has already been severed.");
    }

    private void RequireField(string fieldName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        if (!string.Equals(fieldName, _fieldName, StringComparison.Ordinal))
            throw new InvalidOperationException("A serialized reference collection view was used with a foreign field name.");
        if (State() == ReferenceAttachmentState.Collected)
            throw Collected();
    }

    private void RequireFieldIdentity(uint fieldId, string fieldName)
    {
        if (fieldId != _fieldId)
            throw new InvalidOperationException("A serialized reference collection view was used with a foreign field ID.");
        RequireField(fieldName);
    }

    private void RequireRole(string fieldName, ScriptReferenceCollectionViewKind kind)
    {
        RequireField(fieldName);
        if (_kind != kind)
            throw new InvalidOperationException("A serialized reference collection view was used with a colliding collection role.");
    }

    private void RequireList<T>(string fieldName)
    {
        RequireRole(fieldName, ScriptReferenceCollectionViewKind.List);
        if (_primaryType != typeof(T))
            throw new InvalidOperationException("A serialized reference list was used with a colliding element type.");
    }

    private void RequireDictionary<TKey, TValue>(string fieldName)
        where TKey : notnull
    {
        RequireRole(fieldName, ScriptReferenceCollectionViewKind.Dictionary);
        if (_primaryType != typeof(TKey) || _secondaryType != typeof(TValue))
            throw new InvalidOperationException("A serialized reference dictionary was used with colliding key/value types.");
    }

    private void RequireHashSet<T>(string fieldName)
    {
        RequireRole(fieldName, ScriptReferenceCollectionViewKind.HashSet);
        if (_primaryType != typeof(T))
            throw new InvalidOperationException("A serialized reference set was used with a colliding element type.");
    }

    private List<T> RequireListScratch<T>()
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"List field '{_fieldName}' is null.");
        return _scratch as List<T> ?? throw new InvalidOperationException("Serialized reference list scratch type changed.");
    }

    private Dictionary<TKey, TValue> RequireDictionaryScratch<TKey, TValue>()
        where TKey : notnull
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"Dictionary field '{_fieldName}' is null.");
        return _scratch as Dictionary<TKey, TValue> ?? throw new InvalidOperationException(
            "Serialized reference dictionary scratch type changed.");
    }

    private HashSet<T> RequireHashSetScratch<T>()
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"HashSet field '{_fieldName}' is null.");
        return _scratch as HashSet<T> ?? throw new InvalidOperationException("Serialized reference set scratch type changed.");
    }

    private InvalidOperationException Collected()
    {
        ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
        return new InvalidOperationException(
            $"Collected RID {attachment.ReferenceId} cannot access serialized collection field '{_fieldName}'.");
    }

    private InvalidOperationException UnknownState()
        => new($"Serialized collection field '{_fieldName}' has an unknown reference attachment state.");

    private static Dictionary<TKey, TValue>? NormalizeDictionary<TKey, TValue>(
        Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec)
        where TKey : notnull
    {
        if (value is null)
            return null;
        ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        var normalized = new Dictionary<TKey, TValue>(value.Count, keyCodec.Comparer);
        foreach ((TKey key, TValue item) in value)
        {
            if (!normalized.TryAdd(key, item))
                throw new InvalidOperationException("Detached reference dictionary contains duplicate serialized keys.");
        }
        return normalized;
    }

    private static HashSet<T>? NormalizeHashSet<T>(
        HashSet<T>? value,
        ScriptCollectionCodec<T> codec)
    {
        if (value is null)
            return null;
        if (!ReferenceEquals(value.Comparer, EqualityComparer<T>.Default) &&
            !ReferenceEquals(value.Comparer, ReferenceEqualityComparer.Instance) &&
            value.Comparer is not IScriptCollectionWireComparer &&
            !(typeof(T) == typeof(string) && ReferenceEquals(value.Comparer, StringComparer.Ordinal)))
        {
            throw new NotSupportedException(
                "Detached serialized sets support only the default, canonical wire, ordinal string, or reference-identity comparer.");
        }
        var normalized = new HashSet<T>(codec.Comparer);
        foreach (T item in value)
        {
            if (!normalized.Add(item))
                throw new InvalidOperationException(
                    "Detached serialized set contains duplicate canonical values.");
        }
        return normalized;
    }
}
