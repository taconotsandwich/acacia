namespace Acacia.Engine.Persistence;

public sealed class AutoSaveConfig<T>
    where T : class, new()
{
    /// <summary>The name of the slot each auto-save writes.</summary>
    public required string Slot { get; set; }

    public float IntervalSeconds { get; set; } = 300f;
    public Func<T> DataFactory { get; set; } = null!;
    public Func<SaveMetadata?>? MetadataFactory { get; set; }

    /// <summary>Runs on the script thread when an auto-save starts, before <see cref="DataFactory"/>.</summary>
    public Action? OnStarted { get; set; }

    /// <summary>Runs on the script thread once an auto-save has written its slot.</summary>
    public Action? OnCompleted { get; set; }

    /// <summary>
    /// Runs on the script thread with the error when an auto-save fails: a factory threw, or the
    /// write did. Each start ends in <see cref="OnCompleted"/> or <see cref="OnFailed"/>, unless
    /// auto-save is configured again first.
    /// </summary>
    public Action<Exception>? OnFailed { get; set; }
}
