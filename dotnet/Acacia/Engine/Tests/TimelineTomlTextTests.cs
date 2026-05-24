using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the minimal TOML parser for the inline timeline schema. Round-trip tests verify that
/// parsing the canonical spec section 10 example produces a dict that
/// <see cref="TimelineTomlLoader.Load"/> turns into the expected <see cref="TimelineAsset"/>.
/// </summary>
public class TimelineTomlTextTests
{
    // ---------------------------------------------------------------------
    // Tokenizer / scalar values
    // ---------------------------------------------------------------------

    [Fact]
    public void Parse_FlatKeysOfEachScalarType_DeserializeCorrectly()
    {
        var dict = TimelineTomlText.Parse("""
            duration = 10.5
            ticks = 60
            name = "Cutscene"
            looping = true
            play_on_start = false
            """);

        Assert.Equal(10.5, dict["duration"]);
        Assert.Equal(60L, dict["ticks"]);
        Assert.Equal("Cutscene", dict["name"]);
        Assert.Equal(true, dict["looping"]);
        Assert.Equal(false, dict["play_on_start"]);
    }

    [Fact]
    public void Parse_LineComments_AreStripped()
    {
        var dict = TimelineTomlText.Parse("""
            # leading comment
            duration = 5.0  # trailing comment
            # another full-line comment
            name = "Has # in string"  # comments outside strings still ignored
            """);

        Assert.Equal(5.0, dict["duration"]);
        Assert.Equal("Has # in string", dict["name"]);
    }

    [Fact]
    public void Parse_StringEscapes_AreInterpreted()
    {
        var dict = TimelineTomlText.Parse(@"label = ""line\nbreak\tand\\backslash""");
        Assert.Equal("line\nbreak\tand\\backslash", dict["label"]);
    }

    [Fact]
    public void Parse_Arrays_PreserveOrderAndType()
    {
        var dict = TimelineTomlText.Parse("""
            values = [1.0, 2.0, 3.0]
            names = ["a", "b"]
            flags = [true, false, true]
            ints = [10, 20]
            """);
        Assert.Equal(new object?[] { 1.0, 2.0, 3.0 }, dict["values"]);
        Assert.Equal(new object?[] { "a", "b" }, dict["names"]);
        Assert.Equal(new object?[] { true, false, true }, dict["flags"]);
        Assert.Equal(new object?[] { 10L, 20L }, dict["ints"]);
    }

    [Fact]
    public void Parse_NestedArraysOfNumbers_AreSupported()
    {
        var dict = TimelineTomlText.Parse(@"matrix = [[1, 2], [3, 4]]");
        var outer = (List<object?>)dict["matrix"]!;
        var first = (List<object?>)outer[0]!;
        Assert.Equal(1L, first[0]);
        Assert.Equal(4L, ((List<object?>)outer[1]!)[1]);
    }

    // ---------------------------------------------------------------------
    // Table and array-of-tables
    // ---------------------------------------------------------------------

    [Fact]
    public void Parse_NestedTableHeaders_NestUnderDottedPaths()
    {
        var dict = TimelineTomlText.Parse("""
            [a]
            x = 1

            [a.b]
            y = 2

            [a.b.c]
            z = 3
            """);
        var a = (Dictionary<string, object?>)dict["a"]!;
        Assert.Equal(1L, a["x"]);
        var b = (Dictionary<string, object?>)a["b"]!;
        Assert.Equal(2L, b["y"]);
        var c = (Dictionary<string, object?>)b["c"]!;
        Assert.Equal(3L, c["z"]);
    }

    [Fact]
    public void Parse_ArrayOfTables_AppendsEachEntryInOrder()
    {
        var dict = TimelineTomlText.Parse("""
            [[tracks]]
            name = "A"

            [[tracks]]
            name = "B"

            [[tracks]]
            name = "C"
            """);
        var tracks = (List<object?>)dict["tracks"]!;
        Assert.Equal(3, tracks.Count);
        Assert.Equal("A", ((Dictionary<string, object?>)tracks[0]!)["name"]);
        Assert.Equal("B", ((Dictionary<string, object?>)tracks[1]!)["name"]);
        Assert.Equal("C", ((Dictionary<string, object?>)tracks[2]!)["name"]);
    }

    [Fact]
    public void Parse_NestedArrayOfTables_PathSegmentsResolveToInnerArrays()
    {
        var dict = TimelineTomlText.Parse("""
            [[tracks]]
            name = "Pos"

            [[tracks.clips]]
            start = 0.0

            [[tracks.clips]]
            start = 1.0
            """);
        var tracks = (List<object?>)dict["tracks"]!;
        var track = (Dictionary<string, object?>)tracks[0]!;
        Assert.Equal("Pos", track["name"]);
        var clips = (List<object?>)track["clips"]!;
        Assert.Equal(2, clips.Count);
        Assert.Equal(0.0, ((Dictionary<string, object?>)clips[0]!)["start"]);
        Assert.Equal(1.0, ((Dictionary<string, object?>)clips[1]!)["start"]);
    }

    [Fact]
    public void Parse_BlankLines_AreSkipped()
    {
        var dict = TimelineTomlText.Parse("""


            duration = 1.0


            name = "x"


            """);
        Assert.Equal(1.0, dict["duration"]);
        Assert.Equal("x", dict["name"]);
    }

    // ---------------------------------------------------------------------
    // Error reporting
    // ---------------------------------------------------------------------

    [Fact]
    public void Parse_MalformedTableHeader_Throws()
    {
        // Tomlyn formats positions as "(line,column)". We don't pin the exact text -- only
        // that a FormatException is raised and the parser's diagnostic text is preserved.
        var ex = Assert.Throws<FormatException>(() => TimelineTomlText.Parse("[unterminated"));
        Assert.Contains("parse failed", ex.Message);
    }

    [Fact]
    public void Parse_MissingEquals_Throws()
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlText.Parse("""
            key1 = 1
            this_is_broken
            """));
        Assert.Contains("parse failed", ex.Message);
    }

    [Fact]
    public void Parse_BadEscape_Throws()
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlText.Parse(@"k = ""bad \q escape"""));
        Assert.Contains("parse failed", ex.Message);
    }

    // ---------------------------------------------------------------------
    // End-to-end: parse spec section 10 example and build a TimelineAsset
    // ---------------------------------------------------------------------

    [Fact]
    public void LoadAsset_SpecSection10Example_BuildsExpectedTimeline()
    {
        // Subset of the spec example, focusing on tracks + signals + groups so it stays
        // compact. The asset constructor + loader handle the full validation.
        var asset = TimelineTomlText.LoadAsset("""
            [timeline]
            duration = 10.0

            [[timeline.tracks]]
            name = "CameraPosition"
            type = "TransformPosition"
            target = "."

            [[timeline.tracks.clips]]
            start = 0.0
            duration = 5.0
            interpolation = "Linear"

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 5.0, -10.0]

            [[timeline.tracks.clips.keyframes]]
            time = 5.0
            value = [0.0, 3.0, 0.0]

            [[timeline.signals]]
            time = 2.0
            name = "SubtitleStart"
            payload = "Welcome to the arena."

            [[timeline.signals]]
            time = 8.0
            name = "SubtitleEnd"

            [[timeline.groups]]
            name = "Camera"
            tracks = [0]
            """);

        Assert.Equal(10f, asset.Duration);
        Assert.Single(asset.Tracks);
        Assert.Equal("CameraPosition", asset.Tracks[0].Name);
        Assert.Equal(".", asset.Tracks[0].TargetPath);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);

        Assert.Equal(2, asset.Signals.Count);
        Assert.Equal("SubtitleStart", asset.Signals[0].Name);
        Assert.Equal("Welcome to the arena.", asset.Signals[0].Payload);
        Assert.Equal("SubtitleEnd", asset.Signals[1].Name);

        Assert.Single(asset.Groups);
        Assert.Equal(new[] { 0 }, asset.Groups[0].TrackIndices);
    }

    [Fact]
    public void LoadAsset_MissingTimelineSection_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlText.LoadAsset(@"other = 1"));
    }

    // ---------------------------------------------------------------------
    // Tomlyn-only features that the previous hand-rolled parser did not support.
    // Adding these confirms the library upgrade actually buys us spec compliance.
    // ---------------------------------------------------------------------

    [Fact]
    public void Parse_InlineTable_ProducesNestedDictionary()
    {
        var dict = TimelineTomlText.Parse("""point = { x = 1.0, y = 2.0, z = 3.0 }""");
        var inner = (Dictionary<string, object?>)dict["point"]!;
        Assert.Equal(1.0, inner["x"]);
        Assert.Equal(2.0, inner["y"]);
        Assert.Equal(3.0, inner["z"]);
    }

    [Fact]
    public void Parse_UnderscoredNumbers_ParseAsTheirNumericValue()
    {
        var dict = TimelineTomlText.Parse("""
            big_int = 1_000_000
            big_float = 1_234.567_89
            """);
        Assert.Equal(1_000_000L, dict["big_int"]);
        Assert.Equal(1_234.56789, (double)dict["big_float"]!, 1e-6);
    }

    [Fact]
    public void Parse_HexOctBinIntegers_DecodeCorrectly()
    {
        var dict = TimelineTomlText.Parse("""
            hex = 0xff
            oct = 0o17
            bin = 0b1010
            """);
        Assert.Equal(255L, dict["hex"]);
        Assert.Equal(15L, dict["oct"]);
        Assert.Equal(10L, dict["bin"]);
    }

    [Fact]
    public void Parse_LiteralString_DoesNotInterpretEscapes()
    {
        // Literal strings (single quotes) treat backslashes literally -- matches TOML v1.0.
        var dict = TimelineTomlText.Parse(@"path = 'C:\Users\someone'");
        Assert.Equal(@"C:\Users\someone", dict["path"]);
    }

    [Fact]
    public void Parse_MultiLineBasicString_PreservesContentAcrossNewlines()
    {
        // Use a 4-quote C# raw string so the inner TOML """ delimiter is unambiguous.
        var dict = TimelineTomlText.Parse(""""
            note = """
            line one
            line two
            """
            """");
        var note = (string)dict["note"]!;
        Assert.Contains("line one", note);
        Assert.Contains("line two", note);
    }
}
