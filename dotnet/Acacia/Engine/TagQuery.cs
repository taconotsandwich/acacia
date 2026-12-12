namespace Acacia.Engine;

public enum ActivityPolicy : byte { Active, IncludeInactive }
public enum TagMatch : byte { Exact, Descendants }
public enum TagQueryMode : byte { Any, All, None }

public sealed class TagQuery
{
    private readonly string[] _names;
    public IReadOnlyList<string> Names { get; }
    public TagQueryMode Mode { get; }
    public TagMatch Matching { get; }

    public TagQuery(IEnumerable<string> names, TagQueryMode mode, TagMatch matching = TagMatch.Exact)
    {
        ArgumentNullException.ThrowIfNull(names);
        if (!EnumGuards.IsDefined(mode)) throw new ArgumentOutOfRangeException(nameof(mode));
        if (!EnumGuards.IsDefined(matching)) throw new ArgumentOutOfRangeException(nameof(matching));
        _names = names.ToArray();
        foreach (string name in _names) ValidateName(name);
        Names = Array.AsReadOnly(_names);
        Mode = mode;
        Matching = matching;
    }

    internal string Encode() => string.Join("\n", _names);

    internal static void ValidateName(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        foreach (string segment in name.Split('.'))
        {
            if (segment.Length == 0 || segment.Any(c => !char.IsAsciiLetterOrDigit(c) && c != '_' && c != '-'))
                throw new ArgumentException("Tags require nonempty dot-separated letters, digits, '_' or '-'.", nameof(name));
        }
    }
}
