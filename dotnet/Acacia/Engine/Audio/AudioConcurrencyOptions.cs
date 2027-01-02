namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencyOptions
{
    public IReadOnlyList<string>? Groups { get; init; }

    /// <summary>The game object a group that limits per owner counts this playback for.</summary>
    public AudioOwnerId? Owner { get; init; }

    /// <summary>Count toward group limits but exclude this playback from stealing candidates.</summary>
    public bool Protected { get; init; }

    internal byte[][] CopyNames()
    {
        string[] groups = Groups?.ToArray() ?? [];
        AudioGuards.RequireParameter(
            groups.Length <= 8,
            "concurrency",
            "at most eight concurrency groups are supported"
        );
        var unique = new HashSet<string>(StringComparer.Ordinal);
        var names = new byte[groups.Length][];
        for (int i = 0; i < groups.Length; i++)
        {
            names[i] = Audio.ConcurrencyName(groups[i]);
            AudioGuards.RequireParameter(unique.Add(groups[i]), "concurrency", "duplicate concurrency group");
        }
        return names;
    }
}
