#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// The name and type of one <see cref="Blackboard"/> entry. Declare each key once, as a
/// <c>static readonly</c> field, so every leaf that reads or writes the entry agrees on both.
/// </summary>
/// <typeparam name="T">The type of the value stored under the key.</typeparam>
public readonly struct BlackboardKey<T>
{
    /// <summary>Initializes a new instance of the <see cref="BlackboardKey{T}"/> struct.</summary>
    /// <param name="name">The entry's name.</param>
    /// <exception cref="ArgumentNullException"><paramref name="name"/> is <see langword="null"/>.</exception>
    /// <exception cref="ArgumentException"><paramref name="name"/> is empty or whitespace.</exception>
    public BlackboardKey(string name)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        Name = name;
    }

    /// <summary>Gets the entry's name.</summary>
    public string Name { get; }

    public override string ToString() => Name;
}
