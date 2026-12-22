namespace Acacia.Engine.Persistence;

public sealed class AutoSaveConfig<T>
    where T : class, new()
{
    /// <summary>The name of the slot each auto-save writes.</summary>
    public required string Slot { get; set; }

    public float IntervalSeconds { get; set; } = 300f;
    public Func<T> DataFactory { get; set; } = null!;
    public Func<SaveMetadata?>? MetadataFactory { get; set; }
}
