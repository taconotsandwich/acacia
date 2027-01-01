namespace Acacia.Engine.Timeline;

/// <summary>
/// Data asset for an authored <c>type = "acacia.timeline.timeline"</c> document. Timelines come from the
/// editor; a <see cref="TimelinePlayer"/> plays the asset and scripts never build one in code. The
/// engine data-asset reader hands the baked document tree to <see cref="TimelineTomlLoader.Load"/>,
/// the construction path timeline TOML text uses, because generated data-asset fields cannot
/// express polymorphic clips.
/// </summary>
[AssetCatalogType(AcaciaDataTypeName)]
public sealed class TimelineAsset : AcaciaDataAsset
{
    /// <summary>The <c>type</c> value of authored timeline <c>.acaciadata</c> documents.</summary>
    internal const string AcaciaDataTypeName = "acacia.timeline.timeline";

    /// <summary>Initializes an empty asset, which the data-asset loader populates.</summary>
    internal TimelineAsset() { }

    /// <summary>The timeline built from the loaded document.</summary>
    internal TimelineDefinition? Timeline { get; set; }

    internal static TimelineAsset FromAcaciaDataFields(IReadOnlyDictionary<string, object?> fields) =>
        new() { Timeline = TimelineTomlLoader.Load(fields) };
}
