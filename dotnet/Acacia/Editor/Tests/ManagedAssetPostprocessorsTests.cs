using Acacia.Editor.Assets;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class ManagedAssetPostprocessorsTests
{
    private static readonly AssetId Hero = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f001");
    private static readonly AssetId Gone = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f002");

    [Fact]
    public void Postprocessors_AllRunInOrder_AndListEachFailure()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        var failures = postprocessors.Postprocess(new AssetChanges(new[] { Hero }, Array.Empty<AssetId>()));

        Assert.Equal(
            new[] { $"Asset postprocessor {typeof(RefusePostprocessor).FullName} failed: no room" },
            failures);
        Assert.Equal(new[] { "atlas 1", "refuse", "thumbnails" }, Log);
    }

    [Fact]
    public void Run_ReadsTheChangesTheEditorSent()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        postprocessors.Run($$"""{"imported":["{{Hero}}"],"removed":["{{Gone}}"]}""");

        var changes = Assert.IsType<AssetChanges>(AtlasPostprocessor.Last);
        Assert.Equal(new[] { Hero }, changes.Imported);
        Assert.Equal(new[] { Gone }, changes.Removed);
    }

    [Fact]
    public void AssetsChanged_ReachesItsHandlersWithTheChanges()
    {
        var events = new ManagedEditorEventHost();
        AssetChanges? heard = null;
        Action<AssetChanges> handler = changes => heard = changes;
        Assert.True(events.TryDispatch(
            new EditorHostRequest(
                EditorRoutes.EDITOR_EVENTS_SUBSCRIBE,
                new Dictionary<string, object?> { ["kind"] = EditorEventKind.AssetsChanged, ["handler"] = handler },
                ExpectedResultType: null),
            out var response));
        Assert.Null(response.Error);

        events.Raise($$$"""{"kind":"assetsChanged","changes":{"imported":[],"removed":["{{{Gone}}}"]}}""");

        var changes = Assert.IsType<AssetChanges>(heard);
        Assert.Empty(changes.Imported);
        Assert.Equal(new[] { Gone }, changes.Removed);
    }

    // Listed out of order: the order, not the listing, decides.
    private static ManagedAssetPostprocessors Postprocessors() => new(new[]
    {
        new EditorAssetPostprocessorEntry(typeof(ThumbnailsPostprocessor), 10, () => new ThumbnailsPostprocessor()),
        new EditorAssetPostprocessorEntry(typeof(AtlasPostprocessor), -5, () => new AtlasPostprocessor()),
        new EditorAssetPostprocessorEntry(typeof(RefusePostprocessor), 0, () => new RefusePostprocessor()),
    });

    private static readonly List<string> Log = new();

    internal sealed class AtlasPostprocessor : AssetPostprocessor
    {
        public static AssetChanges? Last { get; private set; }

        public override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Last = changes;
            Log.Add($"atlas {changes.Imported.Count}");
        }
    }

    internal sealed class RefusePostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Log.Add("refuse");
            if (changes.Imported.Contains(Hero))
                throw new InvalidOperationException("no room");
        }
    }

    internal sealed class ThumbnailsPostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAllAssets(AssetChanges changes) => Log.Add("thumbnails");
    }
}
