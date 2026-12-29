using Acacia.Editor.Viewports;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void SnapSettings_RoundTripThroughNativeHostAndRejectInvalidSteps()
    {
        string library = Path.Combine(AppContext.BaseDirectory, NativeEditorLibraryFileName());
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(library);
        using var transport = new NativeEditorHostTransport();
        using var scope = EditorApi.InstallNativeHost(transport);
        var viewport = new Viewport(new ViewportId("world"));
        Assert.False(viewport.SnapSettings.Enabled);
        var settings = new SnapSettings(true, 0.25f, 30f, 0.2f);
        viewport.SnapSettings = settings;
        Assert.Equal(settings, viewport.SnapSettings);
        var error = Assert.Throws<EditorHostException>(() => viewport.SnapSettings = settings with { MoveStep = 0 });
        Assert.Equal(EditorHostErrorKind.InvalidArguments, error.Kind);
        Assert.Equal(settings, viewport.SnapSettings);
    }
}
