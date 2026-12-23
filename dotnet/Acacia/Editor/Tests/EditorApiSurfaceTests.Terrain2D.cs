using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Terrain2D;
using Xunit;
using TerrainComponent = Acacia.Engine.Terrain2D.Terrain2D;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void Terrain2D_NestedEditorScopesRestoreTheOuterQueryTransport()
    {
        var outer = new RecordingTransport
        {
            ResponseJson = """{"value":[[1,2]],"error":null,"message":"","refreshHints":[]}""",
            ResponsesByApi = { ["Acacia.Editor.Session.Spline2D.Validate"] = HostSuccessNull() },
        };
        var inner = new RecordingTransport
        {
            ResponseJson = """{"value":[[3,4]],"error":null,"message":"","refreshHints":[]}""",
        };
        using var outerScope = EditorApi.InstallNativeHost(outer);
        var spline = new Spline2D { Points = [new(Vector2.Zero), new(Vector2.One)] };
        var outline = new List<Vector2>();
        TerrainComponent.ComputeOutline(spline, 16, outline);
        Assert.Equal([new Vector2(1, 2)], outline);
        using (EditorApi.InstallNativeHost(inner))
        {
            TerrainComponent.ComputeOutline(spline, 16, outline);
            Assert.Equal([new Vector2(3, 4)], outline);
        }
        TerrainComponent.ComputeOutline(spline, 16, outline);
        Assert.Equal([new Vector2(1, 2)], outline);
        Assert.Equal(3, outer.RequestJsons.Count);
        Assert.Single(inner.RequestJsons);
        Assert.Contains("Acacia.Editor.Session.Terrain2D.ComputeOutline", inner.RequestJsons[0]);
        var styles = new SplineData<ShapePointStyle>([new ShapePointStyle(), new ShapePointStyle()]);
        Assert.ThrowsAny<ArgumentException>(() =>
            TerrainComponent.TrySplitStyle(spline, styles, float.NaN, out _, out _)
        );
        Assert.Equal(3, outer.RequestJsons.Count);
    }

    [Theory]
    [InlineData("outline")]
    [InlineData("split")]
    [InlineData("refused")]
    public void Terrain2D_QueriesWorkThroughNativeEditorHost(string operation)
    {
        string library = Path.Combine(AppContext.BaseDirectory, NativeEditorLibraryFileName());
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(library);
        using var transport = new NativeEditorHostTransport();
        using var scope = EditorApi.InstallNativeHost(transport);
        SplinePoint2D[] line = [new(new Vector2(-2, 0)), new(new Vector2(2, 0)), new(new Vector2(2, 2))];
        var open = new Spline2D { Points = line };
        var styles = new SplineData<ShapePointStyle>([
            new ShapePointStyle(2f, 3, false),
            new ShapePointStyle(1f, 5, true),
            new ShapePointStyle(),
        ]);
        switch (operation)
        {
            case "outline":
                var results = new List<Vector2> { new(99, 99) };
                TerrainComponent.ComputeOutline(open, 16, results);
                Assert.Equal(line.Select(point => point.Position), results);
                TerrainComponent.ComputeOutline(
                    new Spline2D { Points = [line[0], line[2], line[1]], Closed = true },
                    16,
                    results
                );
                Assert.Equal(new[] { line[0].Position, line[1].Position, line[2].Position }, results);
                break;
            case "split":
                Assert.True(TerrainComponent.TrySplitStyle(open, styles, 0.25f, out int index, out var style));
                Assert.Equal(1, index);
                Assert.Equal(new ShapePointStyle(1.5f, 3, true), style);
                Assert.False(
                    TerrainComponent.TrySplitStyle(
                        new Spline2D { Points = [line[0]] },
                        new SplineData<ShapePointStyle>([styles.Values[0]]),
                        0.5f,
                        out _,
                        out _
                    )
                );
                break;
            case "refused":
                var invalid = new SplineData<ShapePointStyle>([
                    new ShapePointStyle { Height = -1f },
                    new ShapePointStyle(),
                    new ShapePointStyle(),
                ]);
                Assert.ThrowsAny<ArgumentException>(() =>
                    TerrainComponent.TrySplitStyle(open, invalid, 0.5f, out _, out _)
                );
                break;
        }
    }
}
