using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// An authored timeline document baked like the importer bakes it loads through the engine asset
/// system into the same <see cref="TimelineAsset"/> the TOML text path builds.
/// </summary>
public sealed class TimelineRuntimeLoadTests : IDisposable
{
    public TimelineRuntimeLoadTests()
    {
        // Leaving play mode drops custom registrations; built-in names must still resolve.
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();
    }

    public void Dispose() => DataBridge.ClearCache();

    [Fact]
    public void EditorAuthoredDocument_LoadsThroughAssetSystemLikeTomlText()
    {
        TimelineAsset runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.EditorAuthored);

        Assert.Equal(4f, runtime.Duration);
        Assert.Equal(
            new[] { "TransformPosition", "TransformRotation", "TransformScale" },
            runtime.Tracks.Select(track => ((BuiltinTrackTypeId)track.TypeId.Value).ToString()));
        var rotation = Assert.IsType<TimelineCurveClip<Quaternion>>(Assert.Single(runtime.Tracks[1].Clips));
        Assert.Equal(new Quaternion(0f, 0.70710677f, 0f, 0.70710677f), rotation.Curve.Keyframes[^1].Value);
    }

    [Fact]
    public void FullSchemaDocument_LoadsThroughAssetSystemLikeTomlText()
    {
        TimelineAsset runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.FullSchema);

        Assert.Equal(5, runtime.Bindings.Count);
        TimelineClip position = Assert.Single(runtime.Tracks[0].Clips);
        Assert.Equal(1.5f, position.SpeedMultiplier);
        Assert.Equal(ClipExtrapolation.Loop, position.PostExtrapolation);
        Assert.True(runtime.Tracks[1].Muted);
        Assert.Equal("door", Assert.Single(runtime.Markers).Payload["cue"]);
        Assert.Equal(2, Assert.Single(runtime.Groups).TrackIds.Count);
    }

    [Fact]
    public void Reload_RebuildsTimelineOnTheCachedAsset()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        var cached = Assert.IsType<TimelineDataAsset>(DataBridge.GetCached(id));
        TimelineAsset? before = cached.Timeline;

        Assert.Equal(
            0,
            DataBridge.ReloadCachedDataAsset(id, TimelineAuthoredDocuments.Bake(TimelineAuthoredDocuments.FullSchema)));

        Assert.Same(cached, DataBridge.GetCached(id));
        Assert.NotSame(before, cached.Timeline);
        Assert.Single(cached.Timeline!.Markers);
    }

    [Fact]
    public void RuntimeLoadPath_IsCompiledWithoutTheEditorSymbol()
    {
        // Parse the timeline sources with no preprocessor symbols, as a build without
        // AcaciaEditor=true compiles them.
        var parseOptions = new CSharpParseOptions(preprocessorSymbols: Array.Empty<string>());
        var methods = new HashSet<string>(StringComparer.Ordinal);
        var identifiers = new HashSet<string>(StringComparer.Ordinal);
        string sources = Path.Combine(AppContext.BaseDirectory, "Fixtures", "TimelineSources");
        foreach (string path in Directory.EnumerateFiles(sources, "*.cs"))
        {
            SyntaxNode root = CSharpSyntaxTree.ParseText(File.ReadAllText(path), parseOptions).GetRoot();
            foreach (MethodDeclarationSyntax method in root.DescendantNodes().OfType<MethodDeclarationSyntax>())
            {
                if (method.Parent is TypeDeclarationSyntax owner)
                    methods.Add($"{owner.Identifier.Text}.{method.Identifier.Text}");
            }
            identifiers.UnionWith(root.DescendantNodes().OfType<IdentifierNameSyntax>().Select(name => name.Identifier.Text));
        }

        Assert.Contains("TimelineTomlLoader.Load", methods);
        Assert.Contains("TimelineDataAsset.FromAcaciaDataFields", methods);
        Assert.Contains("TimelineRegistry.ResetForPlayExit", methods);
        Assert.Contains("TimelineClipBuilderRegistry.ResetForPlayExit", methods);
        Assert.Contains("TimelinePlayer.Start", methods);
        Assert.DoesNotContain("TimelineTomlText.Parse", methods);
        Assert.DoesNotContain("TimelineTomlText", identifiers);
    }

    private static TimelineAsset AssertLoadsLikeTomlText(string toml)
    {
        AssetId id = TimelineAuthoredDocuments.Cache(toml);
        using var handle = Assets.Load(AssetRef<TimelineDataAsset>.From(id));
        Assert.True(handle.IsLoaded, handle.Error);
        TimelineAsset runtime = Assert.IsType<TimelineAsset>(handle.Asset.Timeline);

        // The data-asset reader consumes the type tag before the loader sees the document.
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        Assert.Equal(TimelineDataAsset.AcaciaDataTypeName, document["type"]);
        document.Remove("type");
        AssertTimelineEqual(TimelineTomlLoader.Load(document), runtime);
        return runtime;
    }

    private static void AssertTimelineEqual(TimelineAsset expected, TimelineAsset actual)
    {
        Assert.Equal(expected.Schema, actual.Schema);
        Assert.Equal(expected.Duration, actual.Duration);
        Assert.Equal(expected.Bindings, actual.Bindings);

        Assert.Equal(expected.Tracks.Count, actual.Tracks.Count);
        foreach (var (track, loaded) in expected.Tracks.Zip(actual.Tracks))
        {
            Assert.Equal(track.Id, loaded.Id);
            Assert.Equal(track.Name, loaded.Name);
            Assert.Equal(track.TypeId, loaded.TypeId);
            Assert.Equal(track.BindingId, loaded.BindingId);
            Assert.Equal(track.Muted, loaded.Muted);
            Assert.Equal(track.Locked, loaded.Locked);
            Assert.Equal(track.Clips.Count, loaded.Clips.Count);
            foreach (var (clip, loadedClip) in track.Clips.Zip(loaded.Clips))
                AssertClipEqual(clip, loadedClip);
        }

        Assert.Equal(expected.Markers.Count, actual.Markers.Count);
        foreach (var (marker, loaded) in expected.Markers.Zip(actual.Markers))
        {
            Assert.Equal(marker.Id, loaded.Id);
            Assert.Equal(marker.TypeId, loaded.TypeId);
            Assert.Equal(marker.Time, loaded.Time);
            Assert.Equal(marker.BindingId, loaded.BindingId);
            Assert.Equal(marker.Payload.OrderBy(pair => pair.Key), loaded.Payload.OrderBy(pair => pair.Key));
        }

        Assert.Equal(expected.Groups.Count, actual.Groups.Count);
        foreach (var (group, loaded) in expected.Groups.Zip(actual.Groups))
        {
            Assert.Equal(group.Id, loaded.Id);
            Assert.Equal(group.Name, loaded.Name);
            Assert.Equal(group.TrackIds, loaded.TrackIds);
        }
    }

    private static void AssertClipEqual(TimelineClip expected, TimelineClip actual)
    {
        Assert.Equal(expected.GetType(), actual.GetType());
        Assert.Equal(expected.Id, actual.Id);
        Assert.Equal(expected.StartTime, actual.StartTime);
        Assert.Equal(expected.Duration, actual.Duration);
        Assert.Equal(expected.SpeedMultiplier, actual.SpeedMultiplier);
        Assert.Equal(expected.BlendInCurve, actual.BlendInCurve);
        Assert.Equal(expected.BlendInDuration, actual.BlendInDuration);
        Assert.Equal(expected.BlendOutCurve, actual.BlendOutCurve);
        Assert.Equal(expected.BlendOutDuration, actual.BlendOutDuration);
        Assert.Equal(expected.PreExtrapolation, actual.PreExtrapolation);
        Assert.Equal(expected.PostExtrapolation, actual.PostExtrapolation);
        switch (expected)
        {
            case TimelineCurveClip<Vector3> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Vector3>)actual).Curve);
                break;
            case TimelineCurveClip<Quaternion> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Quaternion>)actual).Curve);
                break;
            default:
                Assert.Fail($"No comparison for clip type '{expected.GetType()}'.");
                break;
        }
    }

    private static void AssertCurveEqual<T>(AnimationCurve<T> expected, AnimationCurve<T> actual)
    {
        Assert.Equal(expected.Interpolation, actual.Interpolation);
        Assert.Equal(expected.Keyframes, actual.Keyframes);
    }
}
