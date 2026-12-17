using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// The value readers <see cref="StoredFields.TryGet{T}"/> uses in one assembly: the generated
/// tree codecs list one for each type a <c>TryGet</c> call there names.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class StoredValueReaders
{
    private readonly Dictionary<Type, Delegate> _readers = new();

    /// <summary>Adds the reader of a <typeparamref name="T"/> tree node.</summary>
    public StoredValueReaders Add<T>(Func<object, TreeReader, T> read)
    {
        ArgumentNullException.ThrowIfNull(read);
        _readers.Add(typeof(T), read);
        return this;
    }

    /// <summary>
    /// The reader of a <typeparamref name="T"/> node: the one listed for it, or else its registered
    /// tree codec.
    /// </summary>
    internal Func<object, TreeReader, T> For<T>()
    {
        if (_readers.TryGetValue(typeof(T), out Delegate? read))
            return (Func<object, TreeReader, T>)read;
        return TreeSerializer.CanSerialize<T>()
            ? TreeSerializer.ReadNode<T>
            : throw new InvalidOperationException(
                $"No stored-field reader for '{typeof(T)}': TryGet reads the types a tree field can hold, named at the "
                    + "call."
            );
    }
}
