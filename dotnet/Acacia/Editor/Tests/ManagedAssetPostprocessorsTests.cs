using Acacia.Editor.Assets;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class ManagedAssetPostprocessorsTests
{
    private static readonly AssetId Hero = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f001");
    private static readonly AssetId Gone = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f002");
    private static readonly AssetId Moved = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f003");

    private static string ChangesJson =>
        $$"""[{"kind":"imported","asset":"{{Hero}}","path":"assets/hero.test","oldPath":null},"""
        + $$"""{"kind":"deleted","asset":"{{Gone}}","path":"assets/gone.test","oldPath":null},"""
        + $$"""{"kind":"moved","asset":"{{Moved}}","path":"assets/new.test","oldPath":"assets/old.test"}]""";

    private static void AssertChanges(AssetChanges changes) =>
        Assert.Equal(
            new[]
            {
                new AssetChangeEvent(AssetChangeKind.Imported, Hero, "assets/hero.test", null),
                new AssetChangeEvent(AssetChangeKind.Deleted, Gone, "assets/gone.test", null),
                new AssetChangeEvent(AssetChangeKind.Moved, Moved, "assets/new.test", "assets/old.test"),
            },
            changes.Changes
        );

    [Fact]
    public void Postprocessors_AllRunInOrder_AndListEachFailure()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        var failures = postprocessors.Postprocess(
            new AssetChanges(new[] { new AssetChangeEvent(AssetChangeKind.Imported, Hero, "assets/hero.test", null) })
        );

        Assert.Equal(new[] { $"Asset postprocessor {typeof(RefusePostprocessor).FullName} failed: no room" }, failures);
        Assert.Equal(new[] { "atlas 1", "refuse", "thumbnails" }, Log);
    }

    [Fact]
    public void Run_ReadsTheChangesTheEditorSent()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        postprocessors.Run(ChangesJson);

        var changes = Assert.IsType<AssetChanges>(AtlasPostprocessor.Last);
        AssertChanges(changes);
    }

    [Fact]
    public void AssetsChanged_ReachesItsHandlersWithTheChanges()
    {
        var events = new ManagedEditorEventHost();
        AssetChanges? heard = null;
        Action<AssetChanges> handler = changes => heard = changes;
        events.Subscribe(EditorEventKind.AssetsChanged, handler);

        events.Raise($$"""{"kind":"assetsChanged","changes":{{ChangesJson}}}""");

        var changes = Assert.IsType<AssetChanges>(heard);
        AssertChanges(changes);
    }

    [Fact]
    public void Run_RejectsBareIdsAndMovesWithoutTheirOldPath()
    {
        Assert.Throws<InvalidOperationException>(() => Postprocessors().Run("""{"imported":[],"removed":[]}"""));
        Assert.Throws<ArgumentException>(() =>
            Postprocessors().Run($$"""[{"kind":"moved","asset":"{{Moved}}","path":"assets/new.test","oldPath":null}]""")
        );
    }

    [Fact]
    public void Run_WithProcessorSelector_RunsOnlyThatPostprocessor()
    {
        var postprocessors = Postprocessors();
        var thumbnails = typeof(ThumbnailsPostprocessor).FullName!;
        Log.Clear();

        var failures = postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":"{{thumbnails}}"}""");

        Assert.Empty(failures);
        Assert.Equal(new[] { "thumbnails" }, Log);

        var missing = postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":"Missing.Postprocessor"}""");
        Assert.Single(missing);
        Assert.Contains("Missing.Postprocessor", missing[0]);
        Assert.Throws<ArgumentException>(() => postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":42}"""));
    }

    // Listed out of order: the order, not the listing, decides.
    private static ManagedAssetPostprocessors Postprocessors() =>
        new(
            new[]
            {
                new EditorAssetPostprocessorEntry(typeof(ThumbnailsPostprocessor), 10, () =>
                    new ThumbnailsPostprocessor()
                ),
                new EditorAssetPostprocessorEntry(typeof(AtlasPostprocessor), -5, () => new AtlasPostprocessor()),
                new EditorAssetPostprocessorEntry(typeof(RefusePostprocessor), 0, () => new RefusePostprocessor()),
            }
        );

    private static readonly List<string> Log = new();

    internal sealed class AtlasPostprocessor : AssetPostprocessor
    {
        public static AssetChanges? Last { get; private set; }

        public override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Last = changes;
            Log.Add($"atlas {changes.Changes.Count(change => change.Kind == AssetChangeKind.Imported)}");
        }
    }

    internal sealed class RefusePostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Log.Add("refuse");
            if (changes.Changes.Any(change => change.Kind == AssetChangeKind.Imported && change.Asset == Hero))
                throw new InvalidOperationException("no room");
        }
    }

    internal sealed class ThumbnailsPostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAllAssets(AssetChanges changes) => Log.Add("thumbnails");
    }
}
