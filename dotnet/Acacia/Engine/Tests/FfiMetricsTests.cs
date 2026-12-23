using System.Text;
using System.Text.Json;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("SequentialEngineTests")]
public sealed class FfiMetricsTests
{
    [Fact]
    public unsafe void PlayModeRuntime_FfiMetricsHooksReadToggleAndResetCounters()
    {
        bool previous = FfiCallProfiler.Enabled;
        FfiCallProfiler.Reset();
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeSetFfiMetricsEnabled(true));
            Assert.True(FfiCallProfiler.Enabled);

            long start = FfiCallProfiler.GetTimestamp();
            FfiCallProfiler.Record("ecs", FfiCallMode.SnapshotRead, "acacia_test_call", start);

            int length = PlayModeRuntime.InvokeReadFfiMetrics(0, 0, reset: false);
            Assert.True(length > 0);
            byte[] buffer = new byte[length];
            fixed (byte* dst = buffer)
            {
                Assert.Equal(length, PlayModeRuntime.InvokeReadFfiMetrics((nint)dst, length - 1, reset: false));
                Assert.Equal(length, PlayModeRuntime.InvokeReadFfiMetrics((nint)dst, length, reset: false));
                Assert.Equal(-1, PlayModeRuntime.InvokeReadFfiMetrics((nint)dst, length, reset: false));
            }

            using JsonDocument doc = JsonDocument.Parse(Encoding.UTF8.GetString(buffer));
            Assert.True(doc.RootElement.GetProperty("available").GetBoolean());
            Assert.True(doc.RootElement.GetProperty("enabled").GetBoolean());
            JsonElement metric = Assert.Single(doc.RootElement.GetProperty("metrics").EnumerateArray());
            Assert.Equal("ecs", metric.GetProperty("group").GetString());
            Assert.Equal("SnapshotRead", metric.GetProperty("mode").GetString());
            Assert.Equal("acacia_test_call", metric.GetProperty("name").GetString());
            Assert.Equal(1UL, metric.GetProperty("count").GetUInt64());

            Assert.Equal(0, PlayModeRuntime.InvokeResetFfiMetrics());
            int afterResetLen = PlayModeRuntime.InvokeReadFfiMetrics(0, 0, reset: false);
            byte[] afterResetBuf = new byte[afterResetLen];
            fixed (byte* dst = afterResetBuf)
            {
                Assert.Equal(
                    afterResetLen,
                    PlayModeRuntime.InvokeReadFfiMetrics((nint)dst, afterResetLen, reset: false)
                );
            }

            using JsonDocument resetDoc = JsonDocument.Parse(Encoding.UTF8.GetString(afterResetBuf));
            Assert.Empty(resetDoc.RootElement.GetProperty("metrics").EnumerateArray());
            Assert.Equal(-1, PlayModeRuntime.InvokeReadFfiMetrics(0, 1, reset: false));
            Assert.Equal(-1, PlayModeRuntime.InvokeReadFfiMetrics(0, -1, reset: false));
        }
        finally
        {
            FfiCallProfiler.SetEnabled(previous);
            FfiCallProfiler.Reset();
        }
    }
}
