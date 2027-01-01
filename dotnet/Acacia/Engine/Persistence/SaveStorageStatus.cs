namespace Acacia.Engine.Persistence;

/// <summary>Whether save storage can be reached. The default status is unavailable.</summary>
public readonly record struct SaveStorageStatus
{
    private readonly string? _detail;

    private SaveStorageStatus(SaveStorageAvailability availability, string detail)
    {
        Availability = availability;
        _detail = detail;
    }

    public SaveStorageAvailability Availability { get; }

    /// <summary>Why storage is unavailable; empty when it is available.</summary>
    public string Detail => _detail ?? string.Empty;

    public bool IsAvailable => Availability == SaveStorageAvailability.Available;

    public static SaveStorageStatus Available() => new(SaveStorageAvailability.Available, string.Empty);

    public static SaveStorageStatus Unavailable(string detail)
    {
        ArgumentNullException.ThrowIfNull(detail);
        return new(SaveStorageAvailability.Unavailable, detail);
    }
}
