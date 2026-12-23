using System.Numerics;
using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void Spline2D_NestedEditorScopesRestoreTheOuterQueryTransport()
    {
        var outer = new RecordingTransport
        {
            ResponseJson = """{"value":1.5,"error":null,"message":"","refreshHints":[]}""",
            ResponsesByApi = { ["Acacia.Editor.Session.Spline2D.Validate"] = HostSuccessNull() },
        };
        var inner = new RecordingTransport
        {
            ResponseJson = """{"value":2.5,"error":null,"message":"","refreshHints":[]}""",
        };
        using var outerScope = EditorApi.InstallNativeHost(outer);
        var spline = new Spline2D { Points = [new(Vector2.Zero), new(Vector2.One)] };
        Assert.Equal(1.5f, spline.Length);
        using (EditorApi.InstallNativeHost(inner))
            Assert.Equal(2.5f, spline.Length);
        Assert.Equal(1.5f, spline.Length);
        Assert.Equal(3, outer.RequestJsons.Count);
        Assert.Single(inner.RequestJsons);
        Assert.Contains("Acacia.Editor.Session.Spline2D.Validate", outer.RequestJsons[0]);
        Assert.Contains("Acacia.Editor.Session.Spline2D.Length", outer.RequestJsons[1]);
        Assert.Contains("Acacia.Editor.Session.Spline2D.Length", inner.RequestJsons[0]);
        Assert.ThrowsAny<ArgumentException>(() => spline.PositionAt(float.NaN));
    }

    [Theory]
    [InlineData("validate")]
    [InlineData("length")]
    [InlineData("sample")]
    [InlineData("closest")]
    [InlineData("split")]
    public void Spline2D_QueriesWorkThroughNativeEditorHost(string operation)
    {
        string library = Path.Combine(AppContext.BaseDirectory, NativeEditorLibraryFileName());
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(library);
        using var transport = new NativeEditorHostTransport();
        using var scope = EditorApi.InstallNativeHost(transport);
        var corner = new Spline2D { Points = [new(Vector2.Zero), new(new Vector2(3, 0)), new(new Vector2(3, 4))] };
        switch (operation)
        {
            case "validate":
                Assert.Throws<ArgumentException>(() =>
                    new Spline2D { Points = [new(Vector2.Zero, Mode: (SplineTangentMode)9)] }
                );
                break;
            case "length":
                Assert.Equal(7f, corner.Length, 4);
                Assert.Equal(0f, new Spline2D().Length);
                break;
            case "sample":
                AssertNear(new Vector2(1.5f, 0), corner.PositionAt(0.25f));
                AssertNear(new Vector2(0, 1), corner.TangentAt(0.75f));
                Assert.Equal(MathF.PI / 2, corner.RotationAt(0.75f), 4);
                AssertNear(new Vector2(3, 2), corner.PositionAtDistance(5f));
                AssertNear(new Vector2(1, 0), corner.TangentAtDistance(1f));
                Assert.Equal(0f, corner.RotationAtDistance(1f), 4);
                break;
            case "closest":
                Assert.True(corner.TryClosestPoint(new Vector2(4, 2), out var nearest));
                Assert.Equal(0.75f, nearest.Fraction, 4);
                AssertNear(new Vector2(3, 2), nearest.Position);
                Assert.Equal(1f, nearest.Distance, 4);
                Assert.False(new Spline2D().TryClosestPoint(Vector2.Zero, out _));
                break;
            case "split":
                Assert.True(corner.TrySplit(0.25f, out var split));
                Assert.Equal(4, split.Points.Count);
                AssertNear(new Vector2(1.5f, 0), split.Points[1].Position);
                Assert.Equal(SplineTangentMode.Linear, split.Points[1].Mode);
                Assert.False(split.Closed);
                Assert.False(new Spline2D { Points = [new(Vector2.One)] }.TrySplit(0.5f, out _));
                break;
        }
    }

    private static void AssertNear(Vector2 expected, Vector2 actual) =>
        Assert.True(Vector2.Distance(expected, actual) < 1e-3f, $"expected {expected}, got {actual}");
}
