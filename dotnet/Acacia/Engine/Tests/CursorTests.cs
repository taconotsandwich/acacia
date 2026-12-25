using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Cursor.SetIcon"/> over the C ABI, and <see cref="CursorIcon"/>
/// held against the native list of shapes it is the twin of.
/// </summary>
public sealed class CursorTests
{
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
                var error = Assert.Throws<PlatformNotSupportedException>(() => Cursor.SetIcon(icon));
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
