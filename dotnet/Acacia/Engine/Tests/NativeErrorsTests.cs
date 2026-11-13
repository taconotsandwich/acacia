using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="NativeErrors"/> reads the runtime's last error through
/// <c>acacia_get_last_error</c>; the message is set here with
/// <c>acacia_data_report_load_error</c>, which stores any text as the last error.
/// </summary>
public sealed class NativeErrorsTests
{
    [Fact]
    public void TakeLastError_WithoutAnError_ReturnsNull()
    {
        if (!NativeLastErrorAvailable())
            return;
        NativeMethods.acacia_clear_error();

        Assert.Null(NativeErrors.TakeLastError());
        Assert.Equal("Read failed: InvalidArgument", NativeErrors.Describe("Read failed", StatusCode.InvalidArgument));
    }

    [Fact]
    public void TakeLastError_ReturnsTheMessageWithoutItsTerminator()
    {
        if (!NativeLastErrorAvailable())
            return;
        Report("blocks[0].id: bad value");

        Assert.Equal("blocks[0].id: bad value", NativeErrors.TakeLastError());
        Assert.Null(NativeErrors.TakeLastError());
    }

    [Fact]
    public void TakeLastError_ReturnsAMessageLongerThanTheFirstBufferWhole()
    {
        if (!NativeLastErrorAvailable())
            return;
        string message = "start " + string.Concat(Enumerable.Repeat("long détail ", 300)) + "end";
        Assert.True(Encoding.UTF8.GetByteCount(message) > 1024);
        Report(message);

        Assert.Equal(message, NativeErrors.TakeLastError());
    }

    private static unsafe void Report(string message)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(message);
        fixed (byte* ptr = bytes)
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_data_report_load_error((IntPtr)ptr, bytes.Length));
    }

    private static bool NativeLastErrorAvailable() => NativeFfiFixture.IsAvailable(
        "native.last-error",
        "acacia_data_report_load_error",
        "acacia_get_last_error",
        "acacia_clear_error");
}
