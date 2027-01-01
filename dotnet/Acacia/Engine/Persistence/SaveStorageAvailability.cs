namespace Acacia.Engine.Persistence;

public enum SaveStorageAvailability : byte
{
    /// <summary>Storage is not configured or failed its availability check.</summary>
    Unavailable = 0,

    /// <summary>Storage is ready for reads and writes.</summary>
    Available = 1,
}
