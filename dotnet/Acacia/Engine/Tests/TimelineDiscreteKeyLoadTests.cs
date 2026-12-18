using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Keys of the discrete property tracks generated in <see cref="TimelinePropertyTrackTests"/>
/// (bool, int, an enum and an asset reference) in an authored document. They load stepped, and a
/// key of the wrong shape fails the load naming the key, with one message on the TOML text path
/// and on the baked asset path.
/// </summary>
public sealed class TimelineDiscreteKeyLoadTests : IDisposable
{
    private const string Lit = "Acacia.Engine.Tests.LampLitTrack";
    private const string Level = "Acacia.Engine.Tests.LampLevelTrack";
    private const string Mode = "Acacia.Engine.Tests.LampModeTrack";
    private const string Glow = "Acacia.Engine.Tests.LampGlowTrack";
    private const string GlowId = "5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1";

    public TimelineDiscreteKeyLoadTests()
    {
        // Other tests clear the registry; leaving play mode restores the generated tracks.
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();
    }

    public void Dispose() => DataBridge.ClearCache();

    [Theory]
    [InlineData(Lit, "1", "'value' must be a boolean (got System.Int64)")]
    [InlineData(Lit, "\"true\"", "'value' must be a boolean (got System.String)")]
    [InlineData(Level, "1.5", "'value' must be an integer (got System.Double)")]
    [InlineData(Level, "true", "'value' must be an integer (got System.Boolean)")]
    [InlineData(Level, "\"7\"", "'value' must be an integer (got System.String)")]
    [InlineData(Level, "2147483648", "'value' must be within the Int32 range (got 2147483648)")]
    [InlineData(Level, "-2147483649", "'value' must be within the Int32 range (got -2147483649)")]
    [InlineData(Mode, "1", "'value' must be a string (got System.Int64)")]
    [InlineData(Mode, "\"Dim\"", "'value' must name a declared PropertyTrackLampMode member (got 'Dim')")]
    [InlineData(Mode, "\"1\"", "'value' must name a declared PropertyTrackLampMode member (got '1')")]
    [InlineData(Mode, "\"Off, On\"", "'value' must name a declared PropertyTrackLampMode member (got 'Off, On')")]
    [InlineData(Mode, "\" On\"", "'value' must name a declared PropertyTrackLampMode member (got ' On')")]
    [InlineData(
        Mode,
        "\"" + GlowId + "\"",
        "'value' must name a declared PropertyTrackLampMode member (got '" + GlowId + "')"
    )]
    [InlineData(Glow, "1", "'value' must be a string (got System.Int64)")]
    [InlineData(Glow, "\"project://glow.asset\"", "invalid value asset id 'project://glow.asset'")]
    [InlineData(Glow, "\"Blinking\"", "invalid value asset id 'Blinking'")]
    public void WrongKey_FailsNamingTheKeyOnBothPaths(string trackType, string value, string error)
    {
        string toml = TimelineAuthoredDocuments.OneKeyframe(trackType, value);

        Assert.Equal("timeline TOML: " + error, FailOnBothPaths(toml));
    }

    [Theory]
    [InlineData("\"Linear\"", "Linear")]
    [InlineData("\"CubicSpline\"", "CubicSpline")]
    [InlineData("\"Stepped\"", "Stepped")]
    [InlineData("0", "0")]
    public void InterpolationOtherThanStep_FailsNamingTheKeyOnBothPaths(string interpolation, string shown)
    {
        foreach (var (trackType, value) in new[] { (Lit, "true"), (Level, "3"), (Mode, "\"On\""), (Glow, "\"\"") })
        {
            string toml = TimelineAuthoredDocuments.OneKeyframe(trackType, value, "interpolation = " + interpolation);

            Assert.Equal(
                $"timeline TOML: 'interpolation' must be Step for a discrete value (got '{shown}')",
                FailOnBothPaths(toml)
            );
        }
    }

    [Theory]
    [InlineData("")]
    [InlineData("interpolation = \"Step\"")]
    public void DiscreteKeys_LoadSteppedWithOrWithoutTheInterpolationMode(string clipSetting)
    {
        Assert.True(LoadOnlyKey<bool>(Lit, "true", clipSetting));
        Assert.Equal(int.MinValue, LoadOnlyKey<int>(Level, "-2147483648", clipSetting));
        Assert.Equal(
            PropertyTrackLampMode.Blinking,
            LoadOnlyKey<PropertyTrackLampMode>(Mode, "\"Blinking\"", clipSetting)
        );
        Assert.Equal(
            AssetRef<PropertyTrackGlow>.Parse(GlowId),
            LoadOnlyKey<AssetRef<PropertyTrackGlow>>(Glow, "\"" + GlowId + "\"", clipSetting)
        );
        Assert.Equal(
            AssetRef<PropertyTrackGlow>.Empty,
            LoadOnlyKey<AssetRef<PropertyTrackGlow>>(Glow, "\"\"", clipSetting)
        );
    }

    [Fact]
    public void PlainRegistration_RejectsAValueTypeWithoutABuiltInReader()
    {
        var mode = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterPropertyTrack<SilentBinder<PropertyTrackLampMode>, PropertyTrackLampMode>(
                "Tests.ModeWithoutReader",
                new TrackTypeId(71001)
            )
        );
        var text = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterPropertyTrack<SilentBinder<string>, string>(
                "Tests.TextWithoutReader",
                new TrackTypeId(71002)
            )
        );

        Assert.Equal("TValue", mode.ParamName);
        Assert.Equal("TValue", text.ParamName);
        Assert.Contains("has no built-in timeline key reader", mode.Message);
        Assert.False(TimelineRegistry.TryResolveTrackType("Tests.ModeWithoutReader", out _));
        Assert.False(TimelineRegistry.TryResolveTrackType("Tests.TextWithoutReader", out _));
        Assert.False(TimelineRegistry.IsRegistered(new TrackTypeId(71001)));
        Assert.False(TimelineRegistry.IsRegistered(new TrackTypeId(71002)));
    }

    [Fact]
    public void EnumReader_RejectsAMemberNameThatReadsAsAnAssetId()
    {
        var error = Assert.Throws<ArgumentException>(() => TimelineKeyReader.ForEnum<HexNamedMode>());

        Assert.Equal("TEnum", error.ParamName);
        Assert.Contains("member 'abcdefabcdefabcdefabcdefabcdefab' reads as an asset reference", error.Message);
    }

    /// <summary>
    /// Load <paramref name="toml"/> from its text and from its bake, check that both fail with
    /// one message, and return that message.
    /// </summary>
    private static string FailOnBothPaths(string toml)
    {
        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");

        var text = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(document));
        var baked = Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TimelineAuthoredDocuments.Bake(toml))
        );

        Assert.Equal(text.Message, baked.Message);
        return text.Message;
    }

    /// <summary>
    /// Load a one-key document through the asset system and from its text, check that both hold
    /// one stepped clip with the same key, and return the key's value.
    /// </summary>
    private static T LoadOnlyKey<T>(string trackType, string value, string clipSetting)
    {
        string toml = TimelineAuthoredDocuments.OneKeyframe(trackType, value, clipSetting);
        using var handle = Assets.Load(AssetRef<TimelineAsset>.From(TimelineAuthoredDocuments.Cache(toml)));
        Assert.True(handle.IsLoaded, handle.Error);
        var baked = Assert.IsType<TimelineCurveClip<T>>(
            Assert.Single(Assert.Single(handle.Asset.Timeline!.Tracks).Clips)
        );

        Dictionary<string, object?> document = TimelineTomlText.Parse(toml);
        document.Remove("type");
        var text = Assert.IsType<TimelineCurveClip<T>>(TimelineTomlLoader.Load(document).Tracks[0].Clips[0]);

        Assert.Equal(CurveInterpolation.Step, baked.Curve.Interpolation);
        Assert.Equal(CurveInterpolation.Step, text.Curve.Interpolation);
        Assert.Equal(text.Curve.Keys, baked.Curve.Keys);
        return Assert.Single(baked.Curve.Keys).Value;
    }

    private sealed class SilentBinder<T> : ITrackBinder<T>
    {
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void Apply(EntityRef entity, T value) { }
    }

    private enum HexNamedMode
    {
        Off,
        abcdefabcdefabcdefabcdefabcdefab,
    }
}
