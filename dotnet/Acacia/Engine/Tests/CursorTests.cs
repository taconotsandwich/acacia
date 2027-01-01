using System.Numerics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Cursor.SetCursor"/> and <see cref="Cursor.SetIcon"/> over the C ABI, and <see cref="CursorIcon"/>
/// held against the native list of shapes it is the twin of.
/// </summary>
public sealed class CursorTests
{
    private static readonly AssetId SampleTextureId = AssetId.FromUuid(
        new Guid("4d7c12a8-19be-43f0-9b36-2a8e41c7f502")
    );

    [Fact]
    public void CursorIconMatchesTheNativeShapes()
    {
        if (!NativeFfiFixture.IsAvailable("cursor-icon-table", "acacia_input_test_cursor_icon_name"))
            return;

        List<string> native = [];
        for (int index = 0; ; index++)
        {
            string? name = NativeShapeName(index);
            if (name is null)
                break;
            native.Add(name);
        }

        Assert.Equal(native, Enum.GetNames<CursorIcon>());
        Assert.Equal(Enumerable.Range(0, native.Count), Enum.GetValues<CursorIcon>().Select(icon => (int)icon));
    }

    [Fact]
    public void APointerWithoutShapesTakesOnlyTheDefault()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "cursor-icon",
                "acacia_input_test_world_install",
                "acacia_input_test_world_uninstall",
                "acacia_cursor_set_icon",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeMethods.acacia_input_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Cursor.SetIcon(CursorIcon.Default);
            foreach (CursorIcon icon in Enum.GetValues<CursorIcon>())
            {
                if (icon == CursorIcon.Default)
                    continue;
                string lacking = icon == CursorIcon.Hidden ? "Visibility(false)" : "Icon { default: false }";
                var error = Assert.Throws<WindowException>(() => Cursor.SetIcon(icon));
                Assert.Equal(WindowError.UnsupportedPointer, error.Error);
                Assert.Contains(lacking, error.Message, StringComparison.Ordinal);
            }
        }
        finally
        {
            Assert.Equal((byte)1, NativeMethods.acacia_input_test_world_uninstall(world));
        }
    }

    [Fact]
    public void SetIcon_RejectsAnUndefinedShapeBeforeTheNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Cursor.SetIcon((CursorIcon)byte.MaxValue));
    }

    [Fact]
    public void SetCursor_RejectsAnUndefinedModeBeforeTheNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Cursor.SetCursor(TextureRef.Empty, Vector2.Zero, (CursorMode)byte.MaxValue)
        );
    }

    [Fact]
    public void SetCursor_AcceptsEmptyAndRefusesInvalidOrUnsupportedValues()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "cursor-picture",
                "acacia_input_test_world_install",
                "acacia_input_test_world_uninstall",
                "acacia_cursor_set",
                "acacia_window_last_error",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeMethods.acacia_input_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Cursor.SetCursor(TextureRef.Empty, Vector2.Zero);
            Cursor.SetCursor((RuntimeTexture?)null, Vector2.Zero);

            var nanError = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(TextureRef.Empty, new Vector2(float.NaN, 0f))
            );
            Assert.Contains("finite", nanError.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.NonFiniteHotspot, nanError.Error);

            var infError = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(TextureRef.Empty, new Vector2(0f, float.PositiveInfinity))
            );
            Assert.Contains("finite", infError.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.NonFiniteHotspot, infError.Error);

            var softwareError = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(TextureRef.Empty, Vector2.Zero, CursorMode.ForceSoftware)
            );
            Assert.Contains("software", softwareError.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.UnsupportedSoftwareCursor, softwareError.Error);

            using var renderTexture = RuntimeRenderTexture.WrapBorrowed(1);
            var renderError = Assert.Throws<WindowException>(() => Cursor.SetCursor(renderTexture, Vector2.Zero));
            Assert.Contains("CPU pixels", renderError.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.NoCpuPixels, renderError.Error);

            var renderAssetError = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(AssetRef<RenderTextureAsset>.From(SampleTextureId), Vector2.Zero)
            );
            Assert.Contains("CPU pixels", renderAssetError.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.NoCpuPixels, renderAssetError.Error);

            using var runtimeTexture = RuntimeTexture.WrapBorrowed(1);
            var runtimeUnsupported = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(runtimeTexture, Vector2.Zero)
            );
            Assert.Contains("custom cursor", runtimeUnsupported.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.UnsupportedPointer, runtimeUnsupported.Error);

            var assetUnsupported = Assert.Throws<WindowException>(() =>
                Cursor.SetCursor(AssetRef<TextureAsset>.From(SampleTextureId), Vector2.Zero)
            );
            Assert.Contains("custom cursor", assetUnsupported.Message, StringComparison.Ordinal);
            Assert.Equal(WindowError.UnsupportedPointer, assetUnsupported.Error);
        }
        finally
        {
            Assert.Equal((byte)1, NativeMethods.acacia_input_test_world_uninstall(world));
        }
    }

    private static unsafe string? NativeShapeName(int index)
    {
        int required = NativeMethods.acacia_input_test_cursor_icon_name(index, IntPtr.Zero, 0);
        if (required <= 0)
            return null;
        byte[] buffer = new byte[required];
        fixed (byte* ptr = buffer)
        {
            NativeMethods.acacia_input_test_cursor_icon_name(index, (IntPtr)ptr, buffer.Length);
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(buffer);
    }
}
