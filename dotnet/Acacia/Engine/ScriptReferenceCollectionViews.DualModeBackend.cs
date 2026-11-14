using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceDualModeCollectionStorageBackend : IScriptCollectionStorageBackend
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

    public bool IsListNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireList<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.IsListNull(fieldId, fieldName, codec)
            : IsScratchNull();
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

    public bool IsDictionaryNull<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireDictionary<TKey, TValue>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.IsDictionaryNull(fieldId, fieldName, keyCodec, valueCodec)
            : IsScratchNull();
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
}
