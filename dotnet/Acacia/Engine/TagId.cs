namespace Acacia.Engine;

/// <summary>
/// A gameplay tag, named by dot-separated words such as <c>Enemy.Boss</c>. A tag is a descendant of the tags its name
/// starts with. The project registers its tags in its tag settings; a call given a tag that is not registered fails.
/// </summary>
public readonly struct TagId : IEquatable<TagId>
{
    private readonly string? _name;

    /// <summary>The tag called <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">
    /// The name is not dot-separated letters, digits, <c>_</c> or <c>-</c>.
    /// </exception>
    public TagId(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        char previous = '.';
        foreach (char c in name)
        {
            if (c == '.' ? previous == '.' : !char.IsAsciiLetterOrDigit(c) && c != '_' && c != '-')
                throw InvalidName();
            previous = c;
        }
        if (previous == '.')
            throw InvalidName();
        _name = name;
    }

    /// <summary>The name of the tag, empty for <c>default</c>, which names no tag.</summary>
    public string Name => _name ?? "";

    /// <summary>The tag called <paramref name="name"/>.</summary>
    public static TagId From(string name) => new(name);

    /// <summary>The tag called <paramref name="name"/>.</summary>
    public static implicit operator TagId(string name) => new(name);

    public bool Equals(TagId other) => string.Equals(Name, other.Name, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is TagId other && Equals(other);

    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(Name);

    public static bool operator ==(TagId left, TagId right) => left.Equals(right);

    public static bool operator !=(TagId left, TagId right) => !left.Equals(right);

    public override string ToString() => Name;

    internal string RequireName(string parameter) =>
        _name ?? throw new ArgumentException("The tag names no tag.", parameter);

    private static ArgumentException InvalidName() =>
        new("Tags require nonempty dot-separated letters, digits, '_' or '-'.", "name");
}
