using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// An authored timeline document baked like the importer bakes it loads through the engine asset
/// system into the same <see cref="TimelineDefinition"/> the TOML text path builds.
/// </summary>
public sealed class TimelineRuntimeLoadTests : IDisposable
{
    public TimelineRuntimeLoadTests()
    {
        // Other tests clear the registry; leaving play mode restores the built-in and generated tracks.
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();
    }

    public void Dispose() => DataBridge.ClearCache();

    [Fact]
    public void EditorAuthoredDocument_LoadsThroughAssetSystemLikeTomlText()
    {
        TimelineDefinition runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.EditorAuthored);

        Assert.Equal(4f, runtime.Duration);
        Assert.Equal(
            new[] { "Transform3DPosition", "Transform3DRotation", "Transform3DScale" },
            runtime.Tracks.Select(track => ((BuiltinTrackTypeId)track.TypeId.Value).ToString())
        );
        var rotation = Assert.IsType<TimelineCurveClip<Quaternion>>(Assert.Single(runtime.Tracks[1].Clips));
        Assert.Equal(new Quaternion(0f, 0.70710677f, 0f, 0.70710677f), rotation.Curve.Keys[^1].Value);
    }

    [Fact]
    public void FullSchemaDocument_LoadsThroughAssetSystemLikeTomlText()
    {
        TimelineDefinition runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.FullSchema);

        Assert.Equal(5, runtime.Bindings.Count);
        TimelineClip position = Assert.Single(runtime.Tracks[0].Clips);
        Assert.Equal(1.5f, position.SpeedMultiplier);
        Assert.Equal(CurveExtrapolation.Loop, position.PostExtrapolation);
        Assert.True(runtime.Tracks[1].Muted);
        Assert.Equal("door", Assert.Single(runtime.Markers).Payload["cue"]);
        Assert.Equal(2, Assert.Single(runtime.Groups).TrackIds.Count);
    }

    [Fact]
    public void PropertyTrackDocument_LoadsThroughAssetSystemLikeTomlText()
    {
        TimelineDefinition runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.PropertyTracks);

        Assert.Equal(
            new[]
            {
                typeof(TimelineCurveClip<float>),
                typeof(TimelineCurveClip<Vector2>),
                typeof(TimelineCurveClip<Vector3>),
                typeof(TimelineCurveClip<Vector4>),
                typeof(TimelineCurveClip<Quaternion>),
                typeof(TimelineCurveClip<Color>),
            },
            runtime.Tracks.Select(track => Assert.Single(track.Clips).GetType())
        );
        // Colors keep the authored sRGB components.
        var tint = (TimelineCurveClip<Color>)runtime.Tracks[5].Clips[0];
        Assert.Equal(new Color(1f, 0.5f, 0.25f, 1f), tint.Curve.Keys[^1].Value);
    }

    [Fact]
    public void DiscreteTrackDocument_LoadsSteppedThroughAssetSystemLikeTomlText()
    {
        TimelineDefinition runtime = AssertLoadsLikeTomlText(TimelineAuthoredDocuments.DiscreteTracks);

        Assert.Equal(
            new[]
            {
                typeof(TimelineCurveClip<bool>),
                typeof(TimelineCurveClip<int>),
                typeof(TimelineCurveClip<PropertyTrackLampMode>),
                typeof(TimelineCurveClip<AssetRef<PropertyTrackGlow>>),
            },
            runtime.Tracks.Select(track => Assert.Single(track.Clips).GetType())
        );
        // The document leaves the interpolation mode out.
        Assert.All(runtime.Tracks, track =>
            Assert.Equal(CurveInterpolation.Step, ((ITimelineCurveClip)track.Clips[0]).Interpolation)
        );
        var glow = (TimelineCurveClip<AssetRef<PropertyTrackGlow>>)runtime.Tracks[3].Clips[0];
        Assert.Equal(
            new[]
            {
                AssetRef<PropertyTrackGlow>.Parse("5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1"),
                AssetRef<PropertyTrackGlow>.Empty,
                AssetRef<PropertyTrackGlow>.Parse("0b7e9d24-6a13-4c5f-8e21-9d3a4b5c6d7e"),
            },
            glow.Curve.Keys.Select(key => key.Value)
        );
    }

    [Theory]
    [InlineData("Acacia.Engine.Tests.LampOffsetTrack", "[1.0, 2.0, 3.0]", 2)]
    [InlineData("Acacia.Engine.Tests.LampDriftTrack", "[1.0, 2.0]", 3)]
    [InlineData("Transform3DPosition", "[1.0, 2.0, 3.0, 4.0]", 3)]
    [InlineData("Acacia.Engine.Tests.LampChannelsTrack", "[1.0, 2.0, 3.0]", 4)]
    [InlineData("Acacia.Engine.Tests.LampSpinTrack", "[0.0, 0.0, 1.0]", 4)]
    [InlineData("Acacia.Engine.Tests.LampTintTrack", "[1.0, 0.5, 0.25]", 4)]
    public void WrongElementCount_FailsNamingTheKeyOnBothPaths(string trackType, string value, int count)
    {
        string toml = TimelineAuthoredDocuments.OneKeyframe(trackType, value);
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");

        var text = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(document));
        var baked = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        Assert.Contains($"'value' expected {count} values", text.Message);
        Assert.Equal(text.Message, baked.Message);
    }

    [Theory]
    [InlineData("5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1")]
    [InlineData("")]
    public void AudioDocument_LoadsThroughAssetSystemLikeTomlText(string sound)
    {
        TimelineDefinition runtime = AssertLoadsLikeTomlText(AudioDocument(sound));

        var clip = Assert.IsType<TimelineAudioClip>(Assert.Single(runtime.Tracks[0].Clips));
        Assert.Equal(sound, clip.Sound.Id.ToString());
        Assert.Equal(0.5f, clip.FadeOutSeconds);
    }

    [Theory]
    [InlineData("audio:cue")]
    [InlineData("project://audio/cue.wav")]
    [InlineData("not an asset id")]
    public void SoundThatIsNotAnAssetId_FailsNamingTheKeyOnBothPaths(string sound)
    {
        string toml = AudioDocument(sound);
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");

        var text = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(document));
        var baked = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        Assert.Equal($"timeline TOML: invalid sound asset id '{sound}'", text.Message);
        Assert.Equal(text.Message, baked.Message);
    }

    [Fact]
    public void ColorOutsideTheUnitRange_FailsNamingTheKey()
    {
        string toml = TimelineAuthoredDocuments.OneKeyframe(
            "Acacia.Engine.Tests.LampTintTrack",
            "[1.0, 1.5, 0.0, 1.0]"
        );

        var error = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        Assert.Contains("'value' color components must be within [0, 1]", error.Message);
    }

    [Fact]
    public void Reload_RebuildsTimelineOnTheCachedAsset()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        var cached = Assert.IsType<TimelineAsset>(DataBridge.GetCached(id));
        TimelineDefinition? before = cached.Timeline;

        Assert.Equal(
            0,
            DataBridge.ReloadCachedDataAsset(id, TimelineAuthoredDocuments.Bake(TimelineAuthoredDocuments.FullSchema))
        );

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
            SyntaxNode root = CSharpSyntaxTree
                .ParseText(
                    File.ReadAllText(path),
                    parseOptions,
                    cancellationToken: TestContext.Current.CancellationToken
                )
                .GetRoot(TestContext.Current.CancellationToken);
            foreach (MethodDeclarationSyntax method in root.DescendantNodes().OfType<MethodDeclarationSyntax>())
            {
                if (method.Parent is TypeDeclarationSyntax owner)
                    methods.Add($"{owner.Identifier.Text}.{method.Identifier.Text}");
            }
            identifiers.UnionWith(
                root.DescendantNodes().OfType<IdentifierNameSyntax>().Select(name => name.Identifier.Text)
            );
        }

        Assert.Contains("TimelineTomlLoader.Load", methods);
        Assert.Contains("TimelineAsset.FromAcaciaDataFields", methods);
        Assert.Contains("TimelineRegistry.ResetForPlayExit", methods);
        Assert.Contains("TimelineClipBuilderRegistry.ResetForPlayExit", methods);
        Assert.Contains("TimelinePlayer.Start", methods);
        Assert.DoesNotContain("TimelineTomlText.Parse", methods);
        Assert.DoesNotContain("TimelineTomlText", identifiers);
    }

    private static string AudioDocument(string sound) => $$"""
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 2

        [[bindings]]
        id = "Speaker"
        kind = "Entity"
        required = true

        [[tracks]]
        id = "track-cue"
        name = "Cue"
        type = "Audio"
        binding = "Speaker"

        [[tracks.clips]]
        id = "clip-cue"
        start = 0.25
        duration = 1.0
        sound = "{{sound}}"
        fade_out = 0.5
        """;

    internal static TimelineDefinition AssertLoadsLikeTomlText(string toml)
    {
        AssetId id = TimelineAuthoredDocuments.Cache(toml);
        using var handle = Assets.Load(AssetRef<TimelineAsset>.From(id));
        Assert.True(handle.IsLoaded, handle.Error);
        TimelineDefinition runtime = Assert.IsType<TimelineDefinition>(handle.Asset.Timeline);

        // The data-asset reader consumes the type tag before the loader sees the document.
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        Assert.Equal(TimelineAsset.AcaciaDataTypeName, document["type"]);
        document.Remove("type");
        AssertTimelineEqual(TimelineTomlLoader.Load(document), runtime);
        return runtime;
    }

    private static void AssertTimelineEqual(TimelineDefinition expected, TimelineDefinition actual)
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
            case TimelineCurveClip<float> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<float>)actual).Curve);
                break;
            case TimelineCurveClip<Vector2> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Vector2>)actual).Curve);
                break;
            case TimelineCurveClip<Vector3> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Vector3>)actual).Curve);
                break;
            case TimelineCurveClip<Vector4> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Vector4>)actual).Curve);
                break;
            case TimelineCurveClip<Quaternion> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Quaternion>)actual).Curve);
                break;
            case TimelineCurveClip<Color> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<Color>)actual).Curve);
                break;
            case TimelineCurveClip<bool> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<bool>)actual).Curve);
                break;
            case TimelineCurveClip<int> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<int>)actual).Curve);
                break;
            case TimelineCurveClip<PropertyTrackLampMode> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<PropertyTrackLampMode>)actual).Curve);
                break;
            case TimelineCurveClip<AssetRef<PropertyTrackGlow>> curve:
                AssertCurveEqual(curve.Curve, ((TimelineCurveClip<AssetRef<PropertyTrackGlow>>)actual).Curve);
                break;
            case TimelineAudioClip audio:
                Assert.Equal(audio.Sound, ((TimelineAudioClip)actual).Sound);
                Assert.Equal(audio.FadeOutSeconds, ((TimelineAudioClip)actual).FadeOutSeconds);
                break;
            case TimelineAnimationOverrideClip animation:
                Assert.Equal(animation.ParameterName, ((TimelineAnimationOverrideClip)actual).ParameterName);
                AssertCurveEqual(animation.Curve, ((TimelineAnimationOverrideClip)actual).Curve);
                break;
            case TimelineActivationClip activation:
                Assert.Equal(activation.ActiveWhenInClip, ((TimelineActivationClip)actual).ActiveWhenInClip);
                break;
            case TimelineMethodCallClip call:
                Assert.Equal(call.ComponentTypeName, ((TimelineMethodCallClip)actual).ComponentTypeName);
                Assert.Equal(call.MethodName, ((TimelineMethodCallClip)actual).MethodName);
                break;
            case TimelineControlClip control:
                Assert.Equal(control.ControlledBindingId, ((TimelineControlClip)actual).ControlledBindingId);
                Assert.Equal(control.Mode, ((TimelineControlClip)actual).Mode);
                break;
            case TimelineNestedTimelineClip nested:
                Assert.Equal(nested.TimelineBindingId, ((TimelineNestedTimelineClip)actual).TimelineBindingId);
                break;
            case TimelineCameraCutClip cut:
                Assert.Equal(cut.CameraBindingId, ((TimelineCameraCutClip)actual).CameraBindingId);
                break;
            case TimelineCameraBlendClip blend:
                Assert.Equal(blend.FromCameraBindingId, ((TimelineCameraBlendClip)actual).FromCameraBindingId);
                Assert.Equal(blend.ToCameraBindingId, ((TimelineCameraBlendClip)actual).ToCameraBindingId);
                Assert.Equal(blend.BlendCurve, ((TimelineCameraBlendClip)actual).BlendCurve);
                break;
            case TimelinePlayableClip playable:
                Assert.Equal(playable.PlayableBindingId, ((TimelinePlayableClip)actual).PlayableBindingId);
                break;
            default:
                Assert.Fail($"No comparison for clip type '{expected.GetType()}'.");
                break;
        }
    }

    private static void AssertCurveEqual<T>(Curve<T> expected, Curve<T> actual)
    {
        Assert.Equal(expected.Interpolation, actual.Interpolation);
        Assert.Equal(expected.Keys, actual.Keys);
    }

    [Fact]
    public void RetiredUIPropertyTrack_FailsOnBothTomlTextAndBakedPaths()
    {
        const string toml = """
            type = "acacia.timeline.timeline"
            schema = "acacia.timeline"
            duration = 2

            [[bindings]]
            id = "Canvas"
            kind = "Entity"
            required = true

            [[tracks]]
            id = "track-16"
            name = "Opacity"
            type = "UiProperty"
            binding = "Canvas"
            element = "#panel"
            property = "opacity"
            muted = true
            locked = true

            [[tracks.clips]]
            id = "clip-16"
            start = 0.0
            duration = 1.0
            keyframes = [{ time = 0.0, value = 0.0 }, { time = 1.0, value = 1.0 }]
            """;
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");

        var text = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(document));
        var baked = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        const string expected =
            "TimelineAsset: track 'track-16', clip 'clip-16' (tracks[0].clips[0]): "
            + "UiProperty clips were removed. Animate the element in CSS.";
        Assert.Equal(expected, text.Message);
        Assert.Equal(expected, baked.Message);
    }

    [Fact]
    public void EmptyRetiredUIPropertyTrack_FailsExplicitlyOnBothPaths()
    {
        const string toml = """
            type = "acacia.timeline.timeline"
            schema = "acacia.timeline"
            duration = 2

            [[tracks]]
            id = "track-empty"
            name = "Empty"
            type = "UiProperty"
            binding = "Canvas"
            clips = []
            """;
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");

        var text = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(document));
        var baked = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        const string expected =
            "TimelineAsset: track 'track-empty' (tracks[0]): empty track; "
            + "UiProperty tracks were removed. Animate the element in CSS.";
        Assert.Equal(expected, text.Message);
        Assert.Equal(expected, baked.Message);
    }

    [Fact]
    public void RetiredUIPropertyTrackName_IsReservedInTimelineRegistry()
    {
        var customId = new TrackTypeId(60_199);
        var error = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register("UiProperty", customId, static () => new MethodCallBinder())
        );
        Assert.Contains("retired", error.Message);
    }
}
