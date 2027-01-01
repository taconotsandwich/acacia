namespace Acacia.Engine.Audio;

/// <summary>A named output fed from one bus, post-fader.</summary>
public readonly record struct SecondaryOutputConfig
{
    private readonly string? _name;
    private readonly string? _bus;

    /// <summary>The name the output is closed and turned up under.</summary>
    public string Name
    {
        get => _name ?? "";
        init => _name = value;
    }

    /// <summary>The bus the output plays.</summary>
    public string Bus
    {
        get => _bus ?? "";
        init => _bus = value;
    }

    /// <summary>The device to open; null takes the default one of the backend.</summary>
    public string? Device { get; init; }

    /// <summary>The backend to open it with; null takes the one the device belongs to.</summary>
    public AudioBackend? Backend { get; init; }
    public float VolumeDb { get; init; }
}
