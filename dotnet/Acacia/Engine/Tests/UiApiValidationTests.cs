using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class UiApiValidationTests
{
    private static readonly Vector2 ReferenceResolution = new(960.0f, 540.0f);

    [Fact]
    public void Query_RejectsInvalidSelectorBeforeContextOrFfi()
    {
        Assert.Throws<ArgumentNullException>(() => UI.Query(null!));
        Assert.Throws<ArgumentException>(() => UI.Query(" "));
        Assert.Throws<ArgumentNullException>(() => UI.Query(default, null!));
        Assert.Throws<ArgumentException>(() => UI.Query(default, " "));
        Assert.Throws<InvalidEntityException>(() => UI.Query(default, "#root"));
        Assert.Throws<ArgumentOutOfRangeException>(() => UI.HitTest(default, new Vector2(float.NaN, 0.0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => UI.HitTestWindow(default, new Vector2(0.0f, float.PositiveInfinity)));
        Assert.Throws<InvalidEntityException>(() => UI.HitTest(default, Vector2.Zero));
        Assert.Throws<InvalidEntityException>(() => UI.HitTestWindow(default, Vector2.Zero));
    }

    [Fact]
    public void UICanvas_RejectsInvalidValuesBeforeFfi()
    {
        Assert.Throws<ArgumentException>(
            () => UICanvas.Add(
                default,
                Guid.Empty,
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                (RenderMode)99,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                (CanvasScaleMode)99,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                (CanvasScreenMatchMode)99,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                Vector2.Zero,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                2.0f));
        Assert.Throws<InvalidOperationException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceCamera,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidOperationException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.WorldSpace,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidEntityException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                ReferenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidEntityException>(() => UICanvas.Remove(default));

        var canvas = new UICanvas(default);
        Assert.Throws<ArgumentException>(() => canvas.DocumentId = Guid.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.Mode = (RenderMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ScaleMode = (CanvasScaleMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ScreenMatchMode = (CanvasScreenMatchMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ReferenceResolution = Vector2.Zero);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.MatchWidthOrHeight = -1f);
        Assert.Throws<InvalidEntityException>(() => canvas.TargetCamera = default(CameraRef));
        Assert.Throws<InvalidEntityException>(() => canvas.WorldPlacement = default(UIWorldPlacement));
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.PixelsPerUnit = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.WorldSize = default);
    }
}
