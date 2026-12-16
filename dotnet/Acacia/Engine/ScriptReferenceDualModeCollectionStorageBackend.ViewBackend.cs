using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceDualModeCollectionStorageBackend
{
    public void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec
    )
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

    public bool IsHashSetNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireFieldIdentity(fieldId, fieldName);
        RequireHashSet<T>(fieldName);
        return State() == ReferenceAttachmentState.Attached
            ? _attached.IsHashSetNull(fieldId, fieldName, codec)
            : IsScratchNull();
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
                    (ScriptCollectionCodec<TValue>)_secondaryCodec!
                );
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
                _scratch = NormalizeHashSet(value, (ScriptCollectionCodec<T>)_primaryCodec);
                BumpVersion();
                return;
            case ReferenceAttachmentState.Attached:
                _attached.ReplaceWholeSet(_fieldId, _fieldName, value, (ScriptCollectionCodec<T>)_primaryCodec);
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
                "Serialized reference collection scratch can only be captured while its owner is detached."
            );
        }
        RequireScratchAvailable();
        if (_scratch is null)
            return null;
        return _scratch as TCollection
            ?? throw new InvalidOperationException(
                "Serialized reference collection scratch has a colliding managed type."
            );
    }

    internal void ClearScratchAfterAttachment()
    {
        if (State() != ReferenceAttachmentState.Attached)
        {
            throw new InvalidOperationException(
                "Serialized reference collection scratch can only be severed after owner attachment."
            );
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
            throw new InvalidOperationException(
                "A serialized reference collection view was used with a foreign field name."
            );
        if (State() == ReferenceAttachmentState.Collected)
            throw Collected();
    }

    private void RequireFieldIdentity(uint fieldId, string fieldName)
    {
        if (fieldId != _fieldId)
            throw new InvalidOperationException(
                "A serialized reference collection view was used with a foreign field ID."
            );
        RequireField(fieldName);
    }

    private void RequireRole(string fieldName, ScriptReferenceCollectionViewKind kind)
    {
        RequireField(fieldName);
        if (_kind != kind)
            throw new InvalidOperationException(
                "A serialized reference collection view was used with a colliding collection role."
            );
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
            throw new InvalidOperationException(
                "A serialized reference dictionary was used with colliding key/value types."
            );
    }

    private void RequireHashSet<T>(string fieldName)
    {
        RequireRole(fieldName, ScriptReferenceCollectionViewKind.HashSet);
        if (_primaryType != typeof(T))
            throw new InvalidOperationException("A serialized reference set was used with a colliding element type.");
    }

    private bool IsScratchNull()
    {
        RequireScratchAvailable();
        return _scratch is null;
    }

    private List<T> RequireListScratch<T>()
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"List field '{_fieldName}' is null.");
        return _scratch as List<T>
            ?? throw new InvalidOperationException("Serialized reference list scratch type changed.");
    }

    private Dictionary<TKey, TValue> RequireDictionaryScratch<TKey, TValue>()
        where TKey : notnull
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"Dictionary field '{_fieldName}' is null.");
        return _scratch as Dictionary<TKey, TValue>
            ?? throw new InvalidOperationException("Serialized reference dictionary scratch type changed.");
    }

    private HashSet<T> RequireHashSetScratch<T>()
    {
        RequireScratchAvailable();
        if (_scratch is null)
            throw new NullReferenceException($"HashSet field '{_fieldName}' is null.");
        return _scratch as HashSet<T>
            ?? throw new InvalidOperationException("Serialized reference set scratch type changed.");
    }

    private InvalidOperationException Collected()
    {
        ReferenceAttachment attachment = _source.AcaciaReferenceAttachment;
        return new InvalidOperationException(
            $"Collected RID {attachment.ReferenceId} cannot access serialized collection field '{_fieldName}'."
        );
    }

    private InvalidOperationException UnknownState() =>
        new($"Serialized collection field '{_fieldName}' has an unknown reference attachment state.");

    private static Dictionary<TKey, TValue>? NormalizeDictionary<TKey, TValue>(
        Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec
    )
        where TKey : notnull
    {
        if (value is null)
            return null;
        ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        var normalized = new Dictionary<TKey, TValue>(value.Count, keyCodec.Comparer);
        foreach ((TKey key, TValue item) in value)
        {
            if (!normalized.TryAdd(key, item))
                throw new InvalidOperationException(
                    "Detached reference dictionary contains duplicate serialized keys."
                );
        }
        return normalized;
    }

    private static HashSet<T>? NormalizeHashSet<T>(HashSet<T>? value, ScriptCollectionCodec<T> codec)
    {
        if (value is null)
            return null;
        if (
            !ReferenceEquals(value.Comparer, EqualityComparer<T>.Default)
            && !ReferenceEquals(value.Comparer, ReferenceEqualityComparer.Instance)
            && value.Comparer is not IScriptCollectionWireComparer
            && !(typeof(T) == typeof(string) && ReferenceEquals(value.Comparer, StringComparer.Ordinal))
        )
        {
            throw new NotSupportedException(
                "Detached serialized sets support only the default, canonical wire, ordinal string, or reference-"
                    + "identity comparer."
            );
        }
        var normalized = new HashSet<T>(codec.Comparer);
        foreach (T item in value)
        {
            if (!normalized.Add(item))
                throw new InvalidOperationException("Detached serialized set contains duplicate canonical values.");
        }
        return normalized;
    }
}
