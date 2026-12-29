using System.Text.Json;
using Acacia.Editor.Build;

namespace Acacia.Editor;

/// <summary>
/// Decodes the canonical host <see cref="BuildProfile"/> and
/// <see cref="BuildReport"/> JSON payloads delivered to build processors and
/// editor build events using the shared wire codec.
/// </summary>
internal static class PlayerBuildJson
{
    public static BuildProfile Profile(JsonElement build) =>
        NativeEditorHostWire.BuildProfileValue(
            build.Deserialize<EditorHostWireValue>()
                ?? throw new ArgumentException("Build profile payload must not be null.")
        );

    public static BuildReport Report(JsonElement report) =>
        NativeEditorHostWire.BuildReportValue(
            report.Deserialize<EditorHostWireValue>()
                ?? throw new ArgumentException("Build report payload must not be null.")
        );
}
