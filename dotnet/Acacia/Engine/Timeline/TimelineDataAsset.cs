namespace Acacia.Engine.Timeline;

/// <summary>
/// Data asset for an authored <c>type = "Timeline"</c> document. The engine data-asset reader
/// hands the baked document tree to <see cref="TimelineTomlLoader.Load"/>, the construction path
/// timeline TOML text uses, because generated data-asset fields cannot express polymorphic clips.
/// </summary>
[AssetCatalogType(AcaciaDataTypeName)]
public sealed class TimelineDataAsset : AcaciaData
{
    /// <summary>The <c>type</c> value of authored timeline <c>.acaciadata</c> documents.</summary>
    public const string AcaciaDataTypeName = "Timeline";

    /// <summary>The timeline built from the loaded document.</summary>
    public TimelineAsset? Timeline { get; internal set; }

    internal static TimelineDataAsset FromAcaciaDataFields(IReadOnlyDictionary<string, object?> fields) =>
        new() { Timeline = TimelineTomlLoader.Load(fields) };
}
