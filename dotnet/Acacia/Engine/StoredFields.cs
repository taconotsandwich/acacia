using System.Diagnostics.CodeAnalysis;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// The stored table of one value an <see cref="IUpgradable.Upgrade"/> call brings up to date:
/// every key the tree holds, known or not. Reserved keys (<c>$version</c>, <c>$type</c>,
/// <c>$id</c>, and a data asset's <c>type</c>) are left out.
/// </summary>
public readonly ref struct StoredFields
{
    private readonly Dictionary<string, object> _table;
    private readonly TreeReader _reader;
    private readonly StoredValueReaders _readers;
    private readonly bool _reference;

    internal StoredFields(
        Dictionary<string, object> table,
        TreeReader reader,
        StoredValueReaders readers,
        bool reference
    )
    {
        _table = table;
        _reader = reader;
        _readers = readers;
        _reference = reference;
    }

    /// <summary>The stored keys, in the order the tree holds them.</summary>
    public IEnumerable<string> Names
    {
        get
        {
            bool dataReference = _reference && _reader.DataAsset;
            return _table
                .Keys.Where(key => !key.StartsWith('$') && !(dataReference && key == TreeReader.DataTypeKey))
                .ToArray();
        }
    }

    /// <summary>
    /// The value stored under <paramref name="name"/>, converted by the rules a strict read of a
    /// <typeparamref name="T"/> field uses. False when the key is missing or its value does not
    /// convert. <typeparamref name="T"/> is a type a tree field can hold; the source generator
    /// emits a reader for each type a call names, and a type argument left open at the call
    /// reads only a type with a registered tree codec. A <c>[Reference]</c> object, stored in
    /// full or as a <c>$ref</c>, reads as the one instance the rest of the tree shares.
    /// </summary>
    /// <exception cref="InvalidOperationException">No reader exists for <typeparamref name="T"/>.</exception>
    public bool TryGet<T>(string name, [MaybeNullWhen(false)] out T value)
    {
        Func<object, TreeReader, T> read = _readers.For<T>();
        value = default;
        if (
            name.StartsWith('$')
            || !_table.TryGetValue(name, out object? node)
            || (_reference && _reader.DataAsset && name == TreeReader.DataTypeKey)
        )
        {
            return false;
        }
        try
        {
            value = _reader.ReadStored(node, read);
            return true;
        }
        catch (Exception error) when (TreeReader.IsValueError(error))
        {
            value = default;
            return false;
        }
    }
}
