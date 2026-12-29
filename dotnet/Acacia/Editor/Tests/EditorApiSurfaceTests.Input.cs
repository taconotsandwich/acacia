using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void NativeEditorHost_ReportsGameViewKeyValidationErrors()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = """
                {
                  "value": null,
                  "error": {
                    "kind": "State",
                    "message": "game view key input failed: unknown keyboard control 'KeyA'"
                  },
                  "message": "",
                  "refreshHints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var error = Assert.Throws<EditorHostException>(() =>
                EditorApi.Invoke(RouteIds.EDITOR_WINDOW_GAME_VIEW_SEND_INPUT, EditorApi.Arg("keys", new[] { "KeyA" }))
            );
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Contains("unknown keyboard control 'KeyA'", error.Message);

            error = Assert.Throws<EditorHostException>(() =>
                EditorApi.Invoke<object>(
                    RouteIds.EDITOR_WINDOW_GAME_VIEW_SEND_INPUT,
                    EditorApi.Arg("keys", new[] { "KeyA" })
                )
            );
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Contains("unknown keyboard control 'KeyA'", error.Message);
        }
    }
}
