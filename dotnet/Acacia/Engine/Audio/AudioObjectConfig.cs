namespace Acacia.Engine.Audio;

/// <summary>Which positioned voices keep a spatializer of their own, and what the rest fold through.</summary>
public readonly record struct AudioObjectConfig
{
    private readonly string? _bus;

    /// <summary>The bus whose voices are ranked. Voices on other buses are left alone.</summary>
    public string Bus
    {
        get => _bus ?? "";
        init => _bus = value;
    }

    /// <summary>How many voices stay objects.</summary>
    public int MaxObjects { get; init; }

    /// <summary>What the voices over <see cref="MaxObjects"/> are spatialized with.</summary>
    public AudioSpatializer Fallback { get; init; }
}
