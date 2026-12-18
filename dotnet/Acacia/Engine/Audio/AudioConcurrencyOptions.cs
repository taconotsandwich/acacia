namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencyOptions
{
    public IReadOnlyList<string>? Groups { get; init; }
    public ulong Owner { get; init; }

    /// <summary>Count toward group limits but exclude this playback from stealing candidates.</summary>
    public bool Protected { get; init; }

    internal byte[][] CopyNames()
    {
        string[] groups = Groups?.ToArray() ?? [];
        if (groups.Length > 8)
            throw new ArgumentOutOfRangeException(nameof(Groups));
        var unique = new HashSet<string>(StringComparer.Ordinal);
        var names = new byte[groups.Length][];
        for (int i = 0; i < groups.Length; i++)
        {
            names[i] = Audio.ConcurrencyName(groups[i]);
            if (!unique.Add(groups[i]))
                throw new ArgumentException("Duplicate concurrency group", nameof(Groups));
        }
        return names;
    }
}
