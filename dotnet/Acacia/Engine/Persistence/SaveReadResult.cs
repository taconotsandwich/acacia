namespace Acacia.Engine.Persistence;

/// <summary>The save a typed read found in a slot. Only the store builds one.</summary>
public sealed class SaveReadResult<T>
    where T : class
{
    internal SaveReadResult(T data, int dataVersion)
    {
        Data = data;
        DataVersion = dataVersion;
    }

    /// <summary>The decoded save value.</summary>
    public T Data { get; }

    /// <summary>The data version the save was written at, before any upgrade.</summary>
    public int DataVersion { get; }
}
