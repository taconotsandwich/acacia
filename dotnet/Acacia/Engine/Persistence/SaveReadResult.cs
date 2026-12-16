namespace Acacia.Engine.Persistence;

public readonly struct SaveReadResult<T>
    where T : class
{
    internal static SaveReadResult<T> Missing => new(false, null, 0);

    internal SaveReadResult(bool exists, T? data, int schemaVersion)
    {
        Exists = exists;
        Data = data;
        SchemaVersion = schemaVersion;
    }

    public bool Exists { get; init; }
    public T? Data { get; init; }
    public int SchemaVersion { get; init; }
}
