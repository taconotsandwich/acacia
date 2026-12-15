namespace Acacia.Engine.Persistence;

public readonly record struct SaveStorageStatus(
    SaveStorageAvailability Availability,
    string Detail)
{
    public bool IsAvailable => Availability == SaveStorageAvailability.Available;

    public static SaveStorageStatus Available() =>
        new(SaveStorageAvailability.Available, string.Empty);

    public static SaveStorageStatus Unavailable(string detail) =>
        new(SaveStorageAvailability.Unavailable, detail);
}
