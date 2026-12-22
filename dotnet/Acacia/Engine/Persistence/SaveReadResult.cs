namespace Acacia.Engine.Persistence;

public readonly struct SaveReadResult<T>
    where T : class
{
    internal static SaveReadResult<T> Missing => new(false, null, 0);

    internal SaveReadResult(bool exists, T? data, int dataVersion)
    {
        Exists = exists;
        Data = data;
        DataVersion = dataVersion;
    }

    public bool Exists { get; init; }
    public T? Data { get; init; }

    /// <summary>The data version the save was written at; 0 when the slot is empty.</summary>
    public int DataVersion { get; init; }
}
