using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class TimelineTomlLoaderTests
{
    [Theory]
    [InlineData("")]
    [InlineData(" ")]
    public void Load_EmptyTrackType_ReportsAFormatError(string type)
    {
        var track = Tbl(("id", "T"), ("name", "T"), ("type", type), ("binding", "Root"));
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Timeline(("tracks", new[] { track })))
        );
        Assert.Contains("track type", error.Message);
    }

    [Theory]
    [InlineData("")]
    [InlineData(" ")]
    public void Load_EmptyMarkerType_ReportsAFormatError(string type)
    {
        var marker = Tbl(("id", "M"), ("type", type), ("time", 0.0));
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Timeline(("markers", new[] { marker })))
        );
        Assert.Contains("marker type", error.Message);
    }

    [Theory]
    [InlineData("blend_in_curve", 1)]
    [InlineData("blend_out_curve", false)]
    [InlineData("pre_extrapolation", 1)]
    [InlineData("post_extrapolation", true)]
    [InlineData("active_when_in_clip", "true")]
    public void Load_PresentOptionalClipValue_RejectsTheWrongType(string key, object value)
    {
        var clip = Tbl(("id", "C"), ("start", 0.0), ("duration", 1.0), (key, value));
        var track = Tbl(
            ("id", "T"),
            ("name", "T"),
            ("type", "Activation"),
            ("binding", "Root"),
            ("clips", new[] { clip })
        );
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Timeline(("tracks", new[] { track })))
        );
        Assert.Contains(key, error.Message);
    }

    [Theory]
    [InlineData("muted")]
    [InlineData("locked")]
    public void Load_PresentOptionalTrackFlag_RejectsTheWrongType(string key)
    {
        var track = Tbl(("id", "T"), ("name", "T"), ("type", "Activation"), ("binding", "Root"), (key, "false"));
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Timeline(("tracks", new[] { track })))
        );
        Assert.Contains(key, error.Message);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Load_CliplessGeneratedPropertyTrack_ValidatesTrackKeys(bool leavePlayMode)
    {
        TimelineRegistry.ResetForPlayExit();
        if (leavePlayMode)
        {
            TimelineRegistry.Reset();
            TimelineRegistry.ResetForPlayExit();
        }
        var track = Tbl(
            ("id", "T"),
            ("name", "T"),
            ("type", LampIntensityTrack.AcaciaTrackTypeName),
            ("binding", "Root"),
            ("misspelled_setting", true)
        );
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Timeline(("tracks", new[] { track })))
        );
        Assert.Contains("misspelled_setting", error.Message);
    }
}
