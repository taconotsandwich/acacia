using System.Collections;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptCollectionLiveViewTests
{
    [Fact]
    public void LiveViewsShareOneScriptBackendAndRetainNoConcreteOwner()
    {
        var owner = new FakeCollectionScript();
        var list = new AcaciaScriptList<int>(owner, "Numbers", 1, isStringElement: false);
        var dictionary = new AcaciaScriptDictionary<int, string>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<string>.CreateValue(13));
        var set = new AcaciaScriptHashSet<int>(
            owner,
            "Tags",
            ScriptCollectionCodec<int>.CreateValue(1));

        IScriptCollectionStorageBackend backend = GetBackend(list);
        Assert.Same(backend, GetBackend(dictionary));
        Assert.Same(backend, GetBackend(set));

        AssertNoConcreteOwnerField(list);
        AssertNoConcreteOwnerField(dictionary);
        AssertNoConcreteOwnerField(set);
    }

    [Fact]
    public void Dictionary_ExposesLiveViewsAndCompleteMutationSurface()
    {
        var owner = new FakeCollectionScript();
        var dictionary = new AcaciaScriptDictionary<int, string>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<string>.CreateValue(13));

        Assert.Same(dictionary.Keys, dictionary.Keys);
        Assert.Same(dictionary.Values, dictionary.Values);
        dictionary.Add(1, "one");
        Assert.False(dictionary.TryAdd(1, "duplicate"));
        Assert.True(dictionary.TryAdd(2, "two"));
        dictionary[1] = "updated";

        Assert.Equal(2, dictionary.Count);
        Assert.Equal("updated", dictionary[1]);
        Assert.Contains(2, dictionary.Keys);
        Assert.Contains("two", dictionary.Values);

        var keys = new int[2];
        dictionary.Keys.CopyTo(keys, 0);
        Assert.Equal(new[] { 1, 2 }, keys);
        var values = new string[2];
        dictionary.Values.CopyTo(values, 0);
        Assert.Equal(new[] { "updated", "two" }, values);

        Assert.True(dictionary.Remove(1, out string? removed));
        Assert.Equal("updated", removed);
        Assert.False(dictionary.Remove(1, out _));
        Assert.Single(dictionary);
    }

    [Fact]
    public void Dictionary_KeyAndValueEnumerators_ResetWithoutBoxingInnerCursor()
    {
        var owner = new FakeCollectionScript();
        var dictionary = new AcaciaScriptDictionary<int, string>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<string>.CreateValue(13));
        dictionary.Add(7, "seven");
        dictionary.Add(9, "nine");

        IEnumerator keyEnumerator = dictionary.Keys.GetEnumerator();
        Assert.True(keyEnumerator.MoveNext());
        Assert.Equal(7, keyEnumerator.Current);
        keyEnumerator.Reset();
        Assert.True(keyEnumerator.MoveNext());
        Assert.Equal(7, keyEnumerator.Current);

        IEnumerator valueEnumerator = dictionary.Values.GetEnumerator();
        Assert.True(valueEnumerator.MoveNext());
        Assert.Equal("seven", valueEnumerator.Current);
        valueEnumerator.Reset();
        Assert.True(valueEnumerator.MoveNext());
        Assert.Equal("seven", valueEnumerator.Current);
    }

    [Fact]
    public void Dictionary_EnumeratorsInvalidateAndLegacySurfaceValidatesTypes()
    {
        var owner = new FakeCollectionScript();
        var dictionary = new AcaciaScriptDictionary<int, string>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<string>.CreateValue(13));
        dictionary.Add(1, "one");

        AcaciaScriptDictionary<int, string>.Enumerator enumerator = dictionary.GetEnumerator();
        Assert.True(enumerator.MoveNext());
        dictionary.Add(2, "two");
        Assert.Throws<InvalidOperationException>(() => enumerator.MoveNext());

        IDictionary legacy = dictionary;
        Assert.Throws<ArgumentNullException>(() => legacy.Contains(null!));
        Assert.Throws<ArgumentException>(() => legacy.Add("wrong", "value"));
        Assert.Throws<ArgumentException>(() => legacy.Add(3, 42));
        Assert.Null(legacy["wrong"]);

        var entries = new DictionaryEntry[dictionary.Count];
        ((ICollection)legacy).CopyTo(entries, 0);
        Assert.Equal(new[] { 1, 2 }, entries.Select(entry => (int)entry.Key).ToArray());
        IDictionaryEnumerator legacyEnumerator = legacy.GetEnumerator();
        Assert.True(legacyEnumerator.MoveNext());
        Assert.IsType<DictionaryEntry>(((IEnumerator)legacyEnumerator).Current);
        Assert.Throws<ArgumentException>(() => ((ICollection)legacy).CopyTo(new string[2], 0));
    }

    [Fact]
    public void Dictionary_NonGenericEnumeratorPropertiesRequireAValidCurrentEntry()
    {
        var owner = new FakeCollectionScript();
        var dictionary = new AcaciaScriptDictionary<int, string>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<string>.CreateValue(13));
        dictionary.Add(4, "four");

        AcaciaScriptDictionary<int, string>.Enumerator generic = dictionary.GetEnumerator();
        Assert.Equal(default, generic.Current);
        Assert.True(generic.MoveNext());
        Assert.Equal(new KeyValuePair<int, string>(4, "four"), generic.Current);
        Assert.False(generic.MoveNext());
        Assert.Equal(default, generic.Current);

        IEnumerator genericBoxed = ((IEnumerable<KeyValuePair<int, string>>)dictionary).GetEnumerator();
        Assert.Throws<InvalidOperationException>(() => genericBoxed.Current);
        Assert.True(genericBoxed.MoveNext());
        Assert.IsType<KeyValuePair<int, string>>(genericBoxed.Current);
        Assert.False(genericBoxed.MoveNext());
        Assert.Throws<InvalidOperationException>(() => genericBoxed.Current);

        IDictionaryEnumerator legacy = ((IDictionary)dictionary).GetEnumerator();
        AssertDictionaryCursorInvalid(legacy);
        Assert.True(legacy.MoveNext());
        Assert.Equal(new DictionaryEntry(4, "four"), legacy.Entry);
        Assert.Equal(4, legacy.Key);
        Assert.Equal("four", legacy.Value);
        Assert.IsType<DictionaryEntry>(((IEnumerator)legacy).Current);
        Assert.False(legacy.MoveNext());
        AssertDictionaryCursorInvalid(legacy);

        IEnumerator keys = dictionary.Keys.GetEnumerator();
        Assert.Throws<InvalidOperationException>(() => keys.Current);
        Assert.True(keys.MoveNext());
        Assert.Equal(4, keys.Current);
        Assert.False(keys.MoveNext());
        Assert.Throws<InvalidOperationException>(() => keys.Current);

        IEnumerator values = dictionary.Values.GetEnumerator();
        Assert.Throws<InvalidOperationException>(() => values.Current);
        Assert.True(values.MoveNext());
        Assert.Equal("four", values.Current);
        Assert.False(values.MoveNext());
        Assert.Throws<InvalidOperationException>(() => values.Current);

        AcaciaScriptDictionary<int, string>.KeyCollection.Enumerator genericKeys = dictionary.Keys.GetEnumerator();
        Assert.Equal(0, genericKeys.Current);
        Assert.True(genericKeys.MoveNext());
        Assert.False(genericKeys.MoveNext());
        Assert.Equal(0, genericKeys.Current);

        AcaciaScriptDictionary<int, string>.ValueCollection.Enumerator genericValues = dictionary.Values.GetEnumerator();
        Assert.Null(genericValues.Current);
        Assert.True(genericValues.MoveNext());
        Assert.False(genericValues.MoveNext());
        Assert.Null(genericValues.Current);
    }

    [Fact]
    public void HashSet_ImplementsSetAlgebraQueriesAndSelfOperations()
    {
        var owner = new FakeCollectionScript();
        var set = new AcaciaScriptHashSet<int>(
            owner,
            "Tags",
            ScriptCollectionCodec<int>.CreateValue(1));

        Assert.True(set.Add(1));
        Assert.False(set.Add(1));
        set.UnionWith(new[] { 2, 3, 3 });
        Assert.True(set.SetEquals(new[] { 1, 2, 3 }));
        Assert.True(set.IsSupersetOf(new[] { 1, 3 }));
        Assert.True(set.IsProperSupersetOf(new[] { 1, 2 }));
        Assert.True(set.IsSubsetOf(new[] { 0, 1, 2, 3, 4 }));
        Assert.True(set.IsProperSubsetOf(new[] { 0, 1, 2, 3, 4 }));
        Assert.True(set.Overlaps(new[] { 3, 8 }));

        set.IntersectWith(new[] { 2, 3, 4 });
        Assert.True(set.SetEquals(new[] { 2, 3 }));
        set.SymmetricExceptWith(new[] { 3, 4 });
        Assert.True(set.SetEquals(new[] { 2, 4 }));
        set.ExceptWith(new[] { 2 });
        Assert.True(set.SetEquals(new[] { 4 }));
        Assert.True(set.TryGetValue(4, out int actual));
        Assert.Equal(4, actual);

        set.UnionWith(set);
        Assert.True(set.SetEquals(new[] { 4 }));
        set.IntersectWith(set);
        Assert.True(set.SetEquals(new[] { 4 }));
        set.SymmetricExceptWith(set);
        Assert.Empty(set);
    }

    [Fact]
    public void HashSet_RemoveWhereCopyAndEnumeratorInvalidationStayLive()
    {
        var owner = new FakeCollectionScript();
        var set = new AcaciaScriptHashSet<int>(
            owner,
            "Tags",
            ScriptCollectionCodec<int>.CreateValue(1));
        set.UnionWith(new[] { 1, 2, 3, 4 });

        AcaciaScriptHashSet<int>.Enumerator enumerator = set.GetEnumerator();
        Assert.True(enumerator.MoveNext());
        Assert.Equal(2, set.RemoveWhere(value => value % 2 == 0));
        Assert.Throws<InvalidOperationException>(() => enumerator.MoveNext());
        Assert.True(set.SetEquals(new[] { 1, 3 }));

        var typed = new int[2];
        ((ICollection)set).CopyTo(typed, 0);
        Assert.Equal(new[] { 1, 3 }, typed);
        var boxed = new object[2];
        ((ICollection)set).CopyTo(boxed, 0);
        Assert.Equal(new object[] { 1, 3 }, boxed);
        Assert.Throws<ArgumentException>(() => ((ICollection)set).CopyTo(new string[2], 0));
    }

    [Fact]
    public void HashSet_NonGenericCurrentRequiresAValidElement()
    {
        var owner = new FakeCollectionScript();
        var set = new AcaciaScriptHashSet<int>(
            owner,
            "Tags",
            ScriptCollectionCodec<int>.CreateValue(1));
        set.Add(12);

        AcaciaScriptHashSet<int>.Enumerator generic = set.GetEnumerator();
        Assert.Equal(0, generic.Current);
        Assert.True(generic.MoveNext());
        Assert.Equal(12, generic.Current);
        Assert.False(generic.MoveNext());
        Assert.Equal(0, generic.Current);

        IEnumerator nonGeneric = set.GetEnumerator();
        Assert.Throws<InvalidOperationException>(() => nonGeneric.Current);
        Assert.True(nonGeneric.MoveNext());
        Assert.Equal(12, nonGeneric.Current);
        Assert.False(nonGeneric.MoveNext());
        Assert.Throws<InvalidOperationException>(() => nonGeneric.Current);
    }

    [Fact]
    public void EnumeratorConstructionOffScriptThreadFailsBeforeDynamicVersionFfi()
    {
        var owner = new WholeAssignmentHarness();
        var list = new AcaciaScriptList<int>(owner, "Numbers", 1, isStringElement: false);
        var dictionary = new AcaciaScriptDictionary<int, int>(
            owner,
            "Values",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<int>.CreateValue(1));
        var set = new AcaciaScriptHashSet<int>(
            owner,
            "Tags",
            ScriptCollectionCodec<int>.CreateValue(1));
        var errors = new Exception?[3];

        var thread = new Thread(() =>
        {
            errors[0] = Record.Exception(() => _ = list.GetEnumerator());
            errors[1] = Record.Exception(() => _ = dictionary.GetEnumerator());
            errors[2] = Record.Exception(() => _ = set.GetEnumerator());
        });
        thread.Start();
        thread.Join();

        foreach (Exception? error in errors)
        {
            EngineAccessException exception = Assert.IsType<EngineAccessException>(error);
            Assert.Equal(EngineAccessViolation.OffThread, exception.Violation);
        }
    }

    [Fact]
    public void WholeAssignmentsRejectCustomComparersBeforeNativeStorageIsTouched()
    {
        ScriptThread.MarkCurrent();
        var owner = new WholeAssignmentHarness();
        var dictionary = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase)
        {
            ["one"] = 1,
        };
        var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "one" };

        Assert.Throws<NotSupportedException>(() => owner.ReplaceDictionary(dictionary));
        Assert.Throws<NotSupportedException>(() => owner.ReplaceSet(set));
    }

    private static void AssertDictionaryCursorInvalid(IDictionaryEnumerator enumerator)
    {
        Assert.Throws<InvalidOperationException>(() => ((IEnumerator)enumerator).Current);
        Assert.Throws<InvalidOperationException>(() => enumerator.Entry);
        Assert.Throws<InvalidOperationException>(() => enumerator.Key);
        Assert.Throws<InvalidOperationException>(() => enumerator.Value);
    }

    private static IScriptCollectionStorageBackend GetBackend(object view)
    {
        System.Reflection.FieldInfo? field = view.GetType().GetField(
            "_storage",
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic);
        Assert.NotNull(field);
        return Assert.IsAssignableFrom<IScriptCollectionStorageBackend>(field.GetValue(view));
    }

    private static void AssertNoConcreteOwnerField(object view)
    {
        System.Reflection.FieldInfo[] fields = view.GetType().GetFields(
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic);
        Assert.DoesNotContain(fields, field => typeof(AcaciaScript).IsAssignableFrom(field.FieldType));
    }
}

internal sealed class WholeAssignmentHarness : AcaciaScript
{
    internal void ReplaceDictionary(Dictionary<string, int> value)
        => WriteWholeDictionaryValue("Values", 13, 1, value);

    internal void ReplaceSet(HashSet<string> value)
        => WriteWholeHashSetValue("Tags", 13, value);
}

internal sealed class FakeCollectionScript : AcaciaScript
{
    private readonly List<(byte[] Key, byte[] Value)> _dictionary = new();
    private readonly List<byte[]> _set = new();
    private ulong _version = 1;

    internal override ulong CollectionVersion(string name) => _version;

    internal override int DictionaryCount(string name, byte keyTag, byte valueTag) => _dictionary.Count;

    internal override bool DictionaryTryGet(
        string name,
        byte keyTag,
        byte valueTag,
        byte[] key,
        out byte[] value)
    {
        int index = Find(_dictionary.Select(entry => entry.Key), key);
        if (index < 0)
        {
            value = Array.Empty<byte>();
            return false;
        }
        value = (byte[])_dictionary[index].Value.Clone();
        return true;
    }

    internal override DictionaryWriteResult DictionaryUpsert(
        string name,
        byte keyTag,
        byte valueTag,
        byte[] key,
        byte[] value,
        bool addOnly)
    {
        int index = Find(_dictionary.Select(entry => entry.Key), key);
        if (index >= 0)
        {
            if (addOnly)
                return DictionaryWriteResult.AlreadyExists;
            _dictionary[index] = ((byte[])key.Clone(), (byte[])value.Clone());
            _version++;
            return DictionaryWriteResult.Replaced;
        }
        _dictionary.Add(((byte[])key.Clone(), (byte[])value.Clone()));
        _version++;
        return DictionaryWriteResult.Inserted;
    }

    internal override bool DictionaryRemove(string name, byte keyTag, byte valueTag, byte[] key)
    {
        int index = Find(_dictionary.Select(entry => entry.Key), key);
        if (index < 0)
            return false;
        _dictionary.RemoveAt(index);
        _version++;
        return true;
    }

    internal override (byte[] Key, byte[] Value) DictionaryEntry(
        string name,
        byte keyTag,
        byte valueTag,
        int index)
        => ((byte[])_dictionary[index].Key.Clone(), (byte[])_dictionary[index].Value.Clone());

    internal override void DictionaryClear(string name, byte keyTag, byte valueTag)
    {
        if (_dictionary.Count == 0)
            return;
        _dictionary.Clear();
        _version++;
    }

    internal override int HashSetCount(string name, byte elementTag) => _set.Count;

    internal override bool HashSetContains(string name, byte elementTag, byte[] element)
        => Find(_set, element) >= 0;

    internal override bool HashSetAdd(string name, byte elementTag, byte[] element)
    {
        if (Find(_set, element) >= 0)
            return false;
        _set.Add((byte[])element.Clone());
        _version++;
        return true;
    }

    internal override bool HashSetRemove(string name, byte elementTag, byte[] element)
    {
        int index = Find(_set, element);
        if (index < 0)
            return false;
        _set.RemoveAt(index);
        _version++;
        return true;
    }

    internal override byte[] HashSetElement(string name, byte elementTag, int index)
        => (byte[])_set[index].Clone();

    internal override void HashSetClear(string name, byte elementTag)
    {
        if (_set.Count == 0)
            return;
        _set.Clear();
        _version++;
    }

    private static int Find(IEnumerable<byte[]> values, byte[] candidate)
    {
        int index = 0;
        foreach (byte[] value in values)
        {
            if (value.AsSpan().SequenceEqual(candidate))
                return index;
            index++;
        }
        return -1;
    }
}
