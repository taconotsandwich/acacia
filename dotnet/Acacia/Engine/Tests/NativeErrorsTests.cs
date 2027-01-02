using System.Text;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="NativeErrors"/> reads the runtime's last error through
/// <c>acacia_error_get_last</c>; the message is set here with
/// <c>acacia_data_report_load_error</c>, which stores any text as the last error.
/// </summary>
public sealed class NativeErrorsTests
{
    [Fact]
    public void TakeLastError_WithoutAnError_ReturnsNull()
    {
        if (!NativeLastErrorAvailable())
            return;
        NativeMethods.acacia_error_clear();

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

    [Fact]
    public void Describe_WithoutAnError_ReturnsTheFallbackMessage()
    {
        if (!NativeLastErrorAvailable())
            return;
        NativeMethods.acacia_error_clear();

        Assert.Null(NativeErrors.TakeLastError());
        Assert.Equal("operation failed", NativeErrors.Describe("operation failed"));
    }

    [Theory]
    [InlineData(1)]
    [InlineData(326)]
    [InlineData(327)]
    [InlineData(4096)]
    public void TakeLastError_KeepsMultibyteGraphErrorsWholeAcrossTheFirstBuffer(int length)
    {
        if (!NativeGraphErrorsAvailable())
            return;
        string pin = new('音', length);
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Constant(new AudioGraphValue.Float(1f)))
            .Output("value", new(1, pin));

        var error = AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => graph.Validate());
        Assert.Equal(
            $"Source graph validation failed (source graph node 1 pin '{pin}': unknown output pin)",
            error.Message
        );
        Assert.Null(NativeErrors.TakeLastError());
    }

    private static unsafe void Report(string message)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(message);
        fixed (byte* ptr = bytes)
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_data_report_load_error((IntPtr)ptr, bytes.Length));
    }

    private static bool NativeLastErrorAvailable() =>
        NativeFfiFixture.IsAvailable(
            "native.last-error",
            "acacia_data_report_load_error",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

    private static bool NativeGraphErrorsAvailable() =>
        NativeFfiFixture.IsAvailable(
            "native.last-error.audio-source-graph",
            "acacia_audio_source_graph_validate",
            "acacia_error_get_last",
            "acacia_error_clear"
        );
}
