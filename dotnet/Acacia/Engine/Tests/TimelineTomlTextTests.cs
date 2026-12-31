using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the minimal TOML parser for the inline timeline schema. Round-trip tests verify that
/// parsing the canonical example produces a dict that
/// <see cref="TimelineTomlLoader.Load"/> turns into the expected <see cref="TimelineDefinition"/>.
/// </summary>
public class TimelineTomlTextTests
{
    // ---------------------------------------------------------------------
    // Tokenizer / scalar values
    // ---------------------------------------------------------------------

    [Fact]
    public void Parse_FlatKeysOfEachScalarType_DeserializeCorrectly()
    {
        var dict = TimelineTomlText.Parse(
            """
            duration = 10.5
            ticks = 60
            name = "Cutscene"
            looping = true
            play_on_start = false
            """
        );

        Assert.Equal(10.5, dict["duration"]);
        Assert.Equal(60L, dict["ticks"]);
        Assert.Equal("Cutscene", dict["name"]);
        Assert.Equal(true, dict["looping"]);
        Assert.Equal(false, dict["play_on_start"]);
    }

    [Fact]
    public void Parse_LineComments_AreStripped()
    {
        var dict = TimelineTomlText.Parse(
            """
            # leading comment
            duration = 5.0  # trailing comment
            # another full-line comment
            name = "Has # in string"  # comments outside strings still ignored
            """
        );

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
        var dict = TimelineTomlText.Parse(
            """
            values = [1.0, 2.0, 3.0]
            names = ["a", "b"]
            flags = [true, false, true]
            ints = [10, 20]
            """
        );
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
        var dict = TimelineTomlText.Parse(
            """
            [a]
            x = 1

            [a.b]
            y = 2

            [a.b.c]
            z = 3
            """
        );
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
        var dict = TimelineTomlText.Parse(
            """
            [[tracks]]
            name = "A"

            [[tracks]]
            name = "B"

            [[tracks]]
            name = "C"
            """
        );
        var tracks = (List<object?>)dict["tracks"]!;
        Assert.Equal(3, tracks.Count);
        Assert.Equal("A", ((Dictionary<string, object?>)tracks[0]!)["name"]);
        Assert.Equal("B", ((Dictionary<string, object?>)tracks[1]!)["name"]);
        Assert.Equal("C", ((Dictionary<string, object?>)tracks[2]!)["name"]);
    }

    [Fact]
    public void Parse_NestedArrayOfTables_PathSegmentsResolveToInnerArrays()
    {
        var dict = TimelineTomlText.Parse(
            """
            [[tracks]]
            name = "Pos"

            [[tracks.clips]]
            start = 0.0

            [[tracks.clips]]
            start = 1.0
            """
        );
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
        var dict = TimelineTomlText.Parse(
            """


            duration = 1.0


            name = "x"


            """
        );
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
        var ex = Assert.Throws<FormatException>(() =>
            TimelineTomlText.Parse(
                """
                key1 = 1
                this_is_broken
                """
            )
        );
        Assert.Contains("parse failed", ex.Message);
    }

    [Fact]
    public void Parse_BadEscape_Throws()
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlText.Parse(@"k = ""bad \q escape"""));
        Assert.Contains("parse failed", ex.Message);
    }

    // ---------------------------------------------------------------------
    // End-to-end: parse the canonical example and build a TimelineDefinition
    // ---------------------------------------------------------------------

    [Fact]
    public void LoadAsset_SpecSection10Example_BuildsExpectedTimeline()
    {
        // Subset of the canonical example, focusing on tracks + markers + groups so it stays
        // compact. The asset constructor + loader handle the full validation.
        var asset = TimelineTomlText.LoadAsset(
            """
            [timeline]
            schema = "acacia.timeline"
            duration = 10.0

            [[timeline.bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[timeline.tracks]]
            id = "CameraPosition"
            name = "CameraPosition"
            type = "Transform3DPosition"
            binding = "Root"

            [[timeline.tracks.clips]]
            id = "CameraMove"
            start = 0.0
            duration = 5.0
            interpolation = "Linear"

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 5.0, -10.0]

            [[timeline.tracks.clips.keyframes]]
            time = 5.0
            value = [0.0, 3.0, 0.0]

            [[timeline.markers]]
            id = "SubtitleStart"
            type = "Signal"
            time = 2.0
            payload = { value = "Welcome to the arena." }

            [[timeline.markers]]
            id = "SubtitleEnd"
            type = "Signal"
            time = 8.0

            [[timeline.groups]]
            id = "CameraGroup"
            name = "Camera"
            tracks = ["CameraPosition"]
            """
        );

        Assert.Equal(10f, asset.Duration);
        Assert.Single(asset.Tracks);
        Assert.Equal(new TimelineTrackId("CameraPosition"), asset.Tracks[0].Id);
        Assert.Equal("CameraPosition", asset.Tracks[0].Name);
        Assert.Equal(new TimelineBindingId("Root"), asset.Tracks[0].BindingId);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);

        Assert.Equal(2, asset.Markers.Count);
        Assert.Equal(new TimelineMarkerId("SubtitleStart"), asset.Markers[0].Id);
        Assert.Equal(BuiltinMarkerTypeId.Signal.AsHandle(), asset.Markers[0].TypeId);
        Assert.Equal("Welcome to the arena.", asset.Markers[0].Payload["value"]);
        Assert.Equal(new TimelineMarkerId("SubtitleEnd"), asset.Markers[1].Id);

        Assert.Single(asset.Groups);
        Assert.Equal(new TimelineGroupId("CameraGroup"), asset.Groups[0].Id);
        Assert.Equal(new[] { new TimelineTrackId("CameraPosition") }, asset.Groups[0].TrackIds);
    }

    [Fact]
    public void LoadAsset_MissingTimelineSection_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlText.LoadAsset(@"other = 1"));
    }

    /// <summary>
    /// Round-trips the exact flat <c>.acaciadata</c> shape the editor's timeline writer
    /// emits (acacia-editor, M1-M4): a root-level <c>type = "acacia.timeline.timeline"</c> envelope header
    /// followed by the timeline payload, with each track stamped a <c>binding</c> slot and
    /// each clip given a default keyframe ramp + <c>interpolation</c>. The asset layer
    /// splits the envelope <c>type</c> from the payload (see
    /// <c>BinaryValueReader.Parse</c>'s <c>(typeName, fields)</c> return); the timeline loader
    /// consumes only the payload. This asserts the editor-authored payload satisfies the
    /// strict loader -- no schema/binding/keyframe drift.
    /// </summary>
    [Fact]
    public void Load_EditorAuthoredFlatAcaciaData_RoundTrips()
    {
        // Verbatim shape of the acacia-editor writer output (ids made deterministic).
        const string toml = """
            type = "acacia.timeline.timeline"
            schema = "acacia.timeline"
            duration = 10
            markers = []
            groups = []

            [[bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[tracks]]
            id = "track-1"
            name = "Hero Move"
            type = "Transform3DPosition"
            binding = "Root"
            muted = false
            locked = false

            [[tracks.clips]]
            id = "clip-1"
            start = 0.0
            duration = 4.0
            interpolation = "Linear"
            keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 2.0, 0.0] }]
            """;

        var root = TimelineTomlText.Parse(toml);
        // Envelope header is present and identifies the asset kind.
        Assert.Equal("acacia.timeline.timeline", root["type"]);
        // The asset layer hands the loader the payload without the envelope discriminator.
        root.Remove("type");

        var asset = TimelineTomlLoader.Load(root);

        Assert.Equal(TimelineDefinition.SchemaId, asset.Schema);
        Assert.Equal(10f, asset.Duration);
        Assert.Equal(new TimelineBindingId("Root"), asset.Bindings[0].Id);
        Assert.Single(asset.Tracks);
        Assert.Equal(new TimelineTrackId("track-1"), asset.Tracks[0].Id);
        Assert.Equal("Hero Move", asset.Tracks[0].Name);
        Assert.Equal(new TimelineBindingId("Root"), asset.Tracks[0].BindingId);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);
        Assert.Empty(asset.Markers);
        Assert.Empty(asset.Groups);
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
        var dict = TimelineTomlText.Parse(
            """
            big_int = 1_000_000
            big_float = 1_234.567_89
            """
        );
        Assert.Equal(1_000_000L, dict["big_int"]);
        Assert.Equal(1_234.56789, (double)dict["big_float"]!, 1e-6);
    }

    [Fact]
    public void Parse_HexOctBinIntegers_DecodeCorrectly()
    {
        var dict = TimelineTomlText.Parse(
            """
            hex = 0xff
            oct = 0o17
            bin = 0b1010
            """
        );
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
        var dict = TimelineTomlText.Parse(
            """"
            note = """
            line one
            line two
            """
            """"
        );
        var note = (string)dict["note"]!;
        Assert.Contains("line one", note);
        Assert.Contains("line two", note);
    }
}
