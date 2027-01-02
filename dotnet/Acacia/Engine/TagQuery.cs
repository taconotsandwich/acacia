namespace Acacia.Engine;

/// <summary>Which nodes to match by their tags.</summary>
public sealed class TagQuery
{
    private readonly TagId[] _tags;

    /// <summary>The tags the query asks for.</summary>
    public IReadOnlyList<TagId> Tags { get; }

    /// <summary>How many of the tags a node must have.</summary>
    public TagQueryMode Mode { get; }

    /// <summary>Whether a descendant of a tag counts as the tag.</summary>
    public TagMatch Matching { get; }

    public TagQuery(IEnumerable<TagId> tags, TagQueryMode mode, TagMatch matching = TagMatch.Exact)
    {
        ArgumentNullException.ThrowIfNull(tags);
        if (!EnumGuards.IsDefined(mode))
            throw new ArgumentOutOfRangeException(nameof(mode));
        if (!EnumGuards.IsDefined(matching))
            throw new ArgumentOutOfRangeException(nameof(matching));
        _tags = tags.ToArray();
        foreach (TagId tag in _tags)
            tag.RequireName(nameof(tags));
        Tags = Array.AsReadOnly(_tags);
        Mode = mode;
        Matching = matching;
    }

    internal string Encode() => string.Join("\n", _tags.Select(static tag => tag.Name));
}
