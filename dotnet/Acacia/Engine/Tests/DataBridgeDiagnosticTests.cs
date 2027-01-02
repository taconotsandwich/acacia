using System.Text;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class DataBridgeDiagnosticTests : IDisposable
{
    public DataBridgeDiagnosticTests() => DataBridge.ClearCache();

    public void Dispose() => DataBridge.ClearCache();

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public unsafe void InvalidTimelinePayload_ReportsTheOriginalFailureToTheNativeCaller(bool reload)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "data.load-error",
                "acacia_data_report_load_error",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        var original = DataBridge.GetCached(id);
        byte[] name = Encoding.UTF8.GetBytes(id.ToString());
        byte[] payload = TimelineAuthoredDocuments.Bake(
            TimelineAuthoredDocuments.OneKeyframe("Transform3DPosition", "[1.0, 2.0]")
        );
        int result;
        fixed (byte* namePointer = name)
        fixed (byte* payloadPointer = payload)
        {
            result = reload
                ? DataBridge.InvokeReloadDataAsset((nint)namePointer, name.Length, (nint)payloadPointer, payload.Length)
                : DataBridge.InvokeLoadDataAsset(
                    (nint)namePointer,
                    name.Length,
                    0,
                    (nint)payloadPointer,
                    payload.Length
                );
        }

        Assert.Equal(-2, result);
        Assert.Same(original, DataBridge.GetCached(id));
        Assert.Contains("'value' expected 3 values", NativeErrors.TakeLastError());
    }
}
