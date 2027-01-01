using Acacia.Editor.Assets;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class ManagedAssetPostprocessorsTests
{
    private static readonly AssetId Hero = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f001");
    private static readonly AssetId Gone = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f002");
    private static readonly AssetId Moved = AssetId.Parse("5f0c6a52-7d0b-4b51-9c55-a3f1c2b2f003");

    private static readonly string AtlasName = typeof(AtlasPostprocessor).FullName!;
    private static readonly string RefuseName = typeof(RefusePostprocessor).FullName!;
    private static readonly string ThumbnailsName = typeof(ThumbnailsPostprocessor).FullName!;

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
    public void Entries_AreSortedByExecutionOrder_AndSinglePostprocessorFormatsFailure()
    {
        var postprocessors = Postprocessors();
        Assert.Equal(
            new[] { typeof(AtlasPostprocessor), typeof(RefusePostprocessor), typeof(ThumbnailsPostprocessor) },
            postprocessors.Types
        );
        Assert.Equal(new[] { -5, 0, 10 }, postprocessors.Entries.Select(entry => entry.Order).ToArray());

        Log.Clear();
        var changes = new AssetChanges(
            new[] { new AssetChangeEvent(AssetChangeKind.Imported, Hero, "assets/hero.test", null) }
        );
        var failures = new List<string>();
        foreach (var entry in postprocessors.Entries)
        {
            failures.AddRange(postprocessors.Postprocess(changes, entry.PostprocessorType.FullName!));
        }

        Assert.Equal(new[] { $"Asset postprocessor {RefuseName} failed: no room" }, failures);
        Assert.Equal(new[] { "atlas 1", "refuse", "thumbnails" }, Log);
    }

    [Fact]
    public void Run_ReadsTheChangesTheEditorSent()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        Assert.Empty(postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":"{{AtlasName}}"}"""));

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
    public void Run_RejectsBareArrayBareIdsAndMovesWithoutTheirOldPath()
    {
        var postprocessors = Postprocessors();
        Assert.Throws<InvalidOperationException>(() => postprocessors.Run(ChangesJson));
        Assert.Throws<InvalidOperationException>(() => postprocessors.Run("""{"imported":[],"removed":[]}"""));
        var movedJson = $$"""{"kind":"moved","asset":"{{Moved}}","path":"assets/new.test","oldPath":null}""";
        Assert.Throws<ArgumentException>(() =>
            postprocessors.Run($$"""{"changes":[{{movedJson}}],"processor":"{{AtlasName}}"}""")
        );
    }

    [Fact]
    public void Run_RequiresValidProcessorSelector_AndReportsMissingPostprocessor()
    {
        var postprocessors = Postprocessors();
        Log.Clear();

        var failures = postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":"{{ThumbnailsName}}"}""");

        Assert.Empty(failures);
        Assert.Equal(new[] { "thumbnails" }, Log);

        var missing = postprocessors.Run($$"""{"changes":{{ChangesJson}},"processor":"Missing.Postprocessor"}""");
        Assert.Single(missing);
        Assert.Contains("Missing.Postprocessor", missing[0]);

        foreach (
            var bad in new[]
            {
                $$"""{"changes":{{ChangesJson}}}""",
                $$"""{"changes":{{ChangesJson}},"processor":null}""",
                $$"""{"changes":{{ChangesJson}},"processor":42}""",
                $$"""{"changes":{{ChangesJson}},"processor":"   "}""",
            }
        )
        {
            Assert.Throws<ArgumentException>(() => postprocessors.Run(bad));
        }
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

        protected override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Last = changes;
            Log.Add($"atlas {changes.Changes.Count(change => change.Kind == AssetChangeKind.Imported)}");
        }
    }

    internal sealed class RefusePostprocessor : AssetPostprocessor
    {
        protected override void OnPostprocessAllAssets(AssetChanges changes)
        {
            Log.Add("refuse");
            if (changes.Changes.Any(change => change.Kind == AssetChangeKind.Imported && change.Asset == Hero))
                throw new InvalidOperationException("no room");
        }
    }

    internal sealed class ThumbnailsPostprocessor : AssetPostprocessor
    {
        protected override void OnPostprocessAllAssets(AssetChanges changes) => Log.Add("thumbnails");
    }
}
