using System.Numerics;
using Acacia.Engine.Terrain2D;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void ShapeOutline_NestedEditorScopesRestoreTheOuterQueryTransport()
    {
        ShapePoint[] points = [new(Vector2.Zero), new(Vector2.One)];
        var outer = new RecordingTransport
        {
            ResponseJson = """{"value":[1,2],"error":null,"message":"","refreshHints":[]}""",
        };
        var inner = new RecordingTransport
        {
            ResponseJson = """{"value":[3,4],"error":null,"message":"","refreshHints":[]}""",
        };
        using var outerScope = EditorApi.InstallNativeHost(outer);
        Assert.Equal(new Vector2(1, 2), ShapeOutline.Evaluate(points, true, 0, 0.5f));
        using (EditorApi.InstallNativeHost(inner))
            Assert.Equal(new Vector2(3, 4), ShapeOutline.Evaluate(points, true, 0, 0.5f));
        Assert.Equal(new Vector2(1, 2), ShapeOutline.Evaluate(points, true, 0, 0.5f));
        Assert.Equal(2, outer.RequestJsons.Count);
        Assert.Single(inner.RequestJsons);
        Assert.Throws<ArgumentOutOfRangeException>(() => ShapeOutline.Evaluate(points, true, 0, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ShapeOutline.Split(points[0] with { Height = -1 }, points[1], 0.5f, out _, out _, out _)
        );
    }

    [Theory]
    [InlineData("compute")]
    [InlineData("evaluate")]
    [InlineData("nearest")]
    [InlineData("split")]
    [InlineData("winding")]
    public void ShapeOutline_QueriesWorkThroughNativeEditorHost(string operation)
    {
        string library = Path.Combine(AppContext.BaseDirectory, NativeEditorLibraryFileName());
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(library);
        using var transport = new NativeEditorHostTransport();
        using var scope = EditorApi.InstallNativeHost(transport);
        ShapePoint[] line = [new(new Vector2(-2, 0)), new(new Vector2(2, 0))];
        switch (operation)
        {
            case "compute":
                var results = new List<Vector2> { new(99, 99) };
                ShapeOutline.Compute(line, true, 16, results);
                Assert.Equal(new[] { line[0].Position, line[1].Position }, results);
                break;
            case "evaluate":
                Assert.Equal(new Vector2(-1, 0), ShapeOutline.Evaluate(line, true, 0, 0.25f));
                Assert.Throws<ArgumentOutOfRangeException>(() => ShapeOutline.Evaluate(line, true, 1, 0.5f));
                break;
            case "nearest":
                Assert.True(
                    ShapeOutline.FindNearest(
                        line,
                        true,
                        16,
                        new Vector2(0, 0.5f),
                        out int segment,
                        out float t,
                        out float distance
                    )
                );
                Assert.Equal(0, segment);
                Assert.Equal(0.5f, t, 5);
                Assert.Equal(0.5f, distance, 5);
                Assert.False(ShapeOutline.FindNearest([], true, 16, Vector2.Zero, out segment, out t, out distance));
                Assert.Equal(-1, segment);
                break;
            case "split":
                var start = line[0] with
                {
                    RightTangent = new Vector2(1, 2),
                    Mode = ShapeTangentMode.Broken,
                    Height = 2,
                    SpriteVariant = 3,
                };
                var end = line[1] with { LeftTangent = new Vector2(-1, 2), Mode = ShapeTangentMode.Broken };
                ShapeOutline.Split(start, end, 0.5f, out var first, out var inserted, out var last);
                Assert.Equal(1.5f, inserted.Height);
                Assert.Equal(3, inserted.SpriteVariant);
                Assert.Equal(ShapeTangentMode.Continuous, inserted.Mode);
                for (int sample = 0; sample <= 10; sample++)
                {
                    float parameter = sample / 10f;
                    var expected = ShapeOutline.Evaluate([start, end], true, 0, parameter);
                    var actual =
                        parameter <= 0.5f
                            ? ShapeOutline.Evaluate([first, inserted, last], true, 0, parameter * 2)
                            : ShapeOutline.Evaluate([first, inserted, last], true, 1, (parameter - 0.5f) * 2);
                    Assert.True(Vector2.Distance(expected, actual) < 0.0001f);
                }
                break;
            case "winding":
                Vector2[] outline = [new(0, 0), new(0, 1), new(1, 1), new(1, 0)];
                Assert.True(ShapeOutline.IsClockwise(outline));
                Array.Reverse(outline);
                Assert.False(ShapeOutline.IsClockwise(outline));
                break;
        }
    }
}
