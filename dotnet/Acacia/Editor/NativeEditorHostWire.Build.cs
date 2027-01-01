using Acacia.Editor.Build;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    internal static BuildProfile BuildProfileValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BuildProfile(
            new BuildProfileId(RequiredString(fields, "id")),
            RequiredString(fields, "name"),
            RequiredBuildTarget(fields),
            RequiredEnum<BuildConfiguration>(fields, "configuration"),
            OptionalEnum(fields, "role", RuntimeRole.Client),
            RequiredString(fields, "outputPath"),
            RequiredString(fields, "startupNodeAsset"),
            RequiredBool(fields, "development"),
            OptionalBool(fields, "aot")
        );
    }

    internal static BuildReport BuildReportValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        IReadOnlyList<BuildStageTiming> stages =
            fields.TryGetValue("stages", out var rawStages) && rawStages.Kind != EditorHostWireValueKind.Null
                ? rawStages.AsList().Select(BuildStageTimingValue).ToArray()
                : Array.Empty<BuildStageTiming>();
        BundleSizeSummary? bundleSize =
            fields.TryGetValue("bundleSize", out var rawSize) && rawSize.Kind != EditorHostWireValueKind.Null
                ? BundleSizeSummaryValue(rawSize)
                : null;
        return new BuildReport(
            new BuildProfileId(RequiredString(fields, "profile")),
            RequiredEnum<BuildResultKind>(fields, "result"),
            RequiredString(fields, "outputPath"),
            OptionalString(fields, "executablePath"),
            RequiredDurationMillis(fields, "durationMs"),
            RequiredList(fields, "warnings").Select(item => item.AsString()).ToArray(),
            RequiredList(fields, "errors").Select(item => item.AsString()).ToArray(),
            stages,
            bundleSize
        );
    }

    /// <summary>The host's name for a target, which spells the Apple mobile ones as its Rust enum does.</summary>
    private static string BuildTargetName(BuildTarget target) =>
        target switch
        {
            BuildTarget.IOS => "Ios",
            BuildTarget.IOSSimulator => "IosSimulator",
            _ => target.ToString(),
        };

    private static BuildTarget RequiredBuildTarget(IReadOnlyDictionary<string, EditorHostWireValue> fields) =>
        RequiredString(fields, "target") switch
        {
            "Ios" => BuildTarget.IOS,
            "IosSimulator" => BuildTarget.IOSSimulator,
            var name => DataValueReader.ParseEnum<BuildTarget>(name, "target"),
        };

    private static BuildStageTiming BuildStageTimingValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BuildStageTiming(
            RequiredString(fields, "stage"),
            RequiredString(fields, "component"),
            RequiredString(fields, "action"),
            RequiredDurationMillis(fields, "durationMs")
        );
    }

    private static BundleSizeSummary BundleSizeSummaryValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        IReadOnlyList<BundleSizeGroup> groups =
            fields.TryGetValue("groups", out var rawGroups) && rawGroups.Kind != EditorHostWireValueKind.Null
                ? rawGroups.AsList().Select(BundleSizeGroupValue).ToArray()
                : Array.Empty<BundleSizeGroup>();
        return new BundleSizeSummary(
            RequiredString(fields, "root"),
            RequiredBytes(fields, "exeBytes"),
            OptionalU64(fields, "staticLibBytes") is { } staticLib ? checked((long)staticLib) : null,
            RequiredBytes(fields, "scriptsBytes"),
            RequiredBytes(fields, "dataBytes"),
            groups,
            RequiredBytes(fields, "otherBytes"),
            RequiredBytes(fields, "totalBytes")
        );
    }

    private static BundleSizeGroup BundleSizeGroupValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BundleSizeGroup(RequiredString(fields, "name"), RequiredBytes(fields, "bytes"));
    }

    private static long RequiredBytes(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        checked((long)RequiredU64(fields, name));

    private static TimeSpan RequiredDurationMillis(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
    {
        double milliseconds = RequiredFiniteF64(fields, name);
        if (milliseconds < 0.0 || milliseconds > TimeSpan.MaxValue.TotalMilliseconds)
        {
            throw new ArgumentOutOfRangeException(
                name,
                milliseconds,
                $"field '{name}' must be a non-negative duration"
            );
        }

        return TimeSpan.FromMilliseconds(milliseconds);
    }

    private static string RequiredString(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsString()
            : throw new InvalidOperationException($"missing string field '{name}'");

    private static string? OptionalString(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsString() : null;

    private static bool RequiredBool(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsBool()
            : throw new InvalidOperationException($"missing bool field '{name}'");

    private static bool? OptionalBool(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsBool() : null;

    private static T OptionalEnum<T>(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name, T fallback)
        where T : struct, Enum => fields.ContainsKey(name) ? RequiredEnum<T>(fields, name) : fallback;

    // Protocol enums follow the authored enum rule: a declared name, its snake_case
    // form, or a declared integer value.
    private static T RequiredEnum<T>(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
        where T : struct, Enum
    {
        var value = RequiredValue(fields, name);
        return (T)
            DataValueReader.ToEnum(
                typeof(T),
                value.Kind switch
                {
                    EditorHostWireValueKind.String => value.AsString(),
                    EditorHostWireValueKind.I64 => value.AsI64(),
                    _ => value.Kind,
                },
                name
            );
    }

    private static EditorHostWireValue RequiredValue(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name
    ) =>
        fields.TryGetValue(name, out var value)
            ? value
            : throw new InvalidOperationException($"missing field '{name}'");

    private static ulong RequiredU64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsU64()
            : throw new InvalidOperationException($"missing unsigned integer field '{name}'");

    private static ulong? OptionalU64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsU64() : null;

    private static double RequiredF64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsF64()
            : throw new InvalidOperationException($"missing number field '{name}'");

    private static double RequiredFiniteF64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
    {
        double number = RequiredF64(fields, name);
        return double.IsFinite(number)
            ? number
            : throw new InvalidOperationException($"field '{name}' must be a finite number");
    }

    private static IReadOnlyList<EditorHostWireValue> RequiredList(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name
    ) =>
        fields.TryGetValue(name, out var value)
            ? value.AsList()
            : throw new InvalidOperationException($"missing list field '{name}'");
}
