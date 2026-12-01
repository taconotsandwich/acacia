using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{

    private sealed class RecordingHost : IEditorHost
    {
        public Dictionary<string, object?> ReturnValues { get; } = new();

        public Dictionary<string, EditorHostError> Errors { get; } = new();

        public List<EditorHostRequest> Calls { get; } = new();

        public EditorHostResponse Dispatch(EditorHostRequest request)
        {
            Calls.Add(request);
            if (Errors.TryGetValue(request.Api, out var error))
            {
                return new EditorHostResponse(Value: null, error);
            }

            return ReturnValues.TryGetValue(request.Api, out var value)
                ? EditorHostResponse.Success(value)
                : EditorHostResponse.Success();
        }
    }

    private sealed class RecordingTransport : IEditorHostTransport
    {
        public string? RequestJson { get; private set; }

        public List<string> RequestJsons { get; } = new();

        public Dictionary<string, string> ResponsesByApi { get; } = new(StringComparer.Ordinal);

        public string ResponseJson { get; set; } = HostSuccessNull();

        public string Dispatch(string requestJson)
        {
            RequestJson = requestJson;
            RequestJsons.Add(requestJson);
            var api = RequestApi(requestJson);
            return ResponsesByApi.TryGetValue(api, out var response)
                ? response
                : ResponseJson;
        }
    }

    private static string RequestApi(string requestJson)
    {
        using var document = JsonDocument.Parse(requestJson);
        return document.RootElement.GetProperty("api").GetString() ?? string.Empty;
    }

    private static string HostSuccessNull() =>
        """
        {
          "value": null,
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessString(string value) =>
        $$"""
        {
          "value": {{JsonSerializer.Serialize(value)}},
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessBool(bool value) =>
        $$"""
        {
          "value": {{value.ToString().ToLowerInvariant()}},
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessStringList(params string[] values)
    {
        var listJson = JsonSerializer.Serialize(values);
        return $$"""
        {
          "value": {{listJson}},
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;
    }

    private static string HostSuccessEnginePackageState() =>
        """
        {
          "value": {
            "requested": ["acacia-ui"],
            "enabled": ["acacia-core", "acacia-ui"],
            "packages": [
              {
                "id": "acacia-core",
                "displayName": "Acacia Core",
                "description": "Core package.",
                "required": true,
                "requires": [],
                "requested": false,
                "enabled": true
              },
              {
                "id": "acacia-ui",
                "displayName": "UI",
                "description": "UI package.",
                "required": false,
                "requires": ["acacia-input"],
                "requested": true,
                "enabled": true
              }
            ]
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessEnginePackageSelection() =>
        """
        {
          "value": {
            "requested": ["acacia-ui"],
            "enabled": ["acacia-core", "acacia-ui"]
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessJobStart(string jobId, string message) =>
        $$"""
        {
          "value": {
            "jobId": {{jobId}},
            "message": "{{message}}"
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessAssetRefreshResult(
        int assetCount,
        int staleCount,
        int importedCount) =>
        $$"""
        {
          "value": {
            "assetCount": {{assetCount}},
            "staleCount": {{staleCount}},
            "importedCount": {{importedCount}}
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessWorldDocument(string path, string name) =>
        $$"""
        {
          "value": {
            "id": "{{path}}",
            "path": "{{path}}",
            "name": "{{name}}"
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostSuccessImporterList() =>
        HostSuccessImporterList("v1", "acacia-core", "source");

    private static string HostSuccessImporterList(
        string? algorithmVersion,
        string? package,
        string? stage)
    {
        var algorithmVersionField = algorithmVersion is not null
            ? $",\n              \"algorithmVersion\": \"{algorithmVersion}\""
            : string.Empty;
        var packageField = package is not null
            ? $",\n              \"package\": \"{package}\""
            : string.Empty;
        var stageField = stage is not null
            ? $",\n              \"stage\": \"{stage}\""
            : string.Empty;
        return $$"""
        {
          "value": [
            {
              "id": "copy",
              "extensions": ["txt"]{{algorithmVersionField}}{{packageField}}{{stageField}}
            }
          ],
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;
    }

    private static string HostSuccessBuildReport(
        BuildProfileId profile,
        BuildResultKind result,
        string outputPath) =>
        $$"""
        {
          "value": {
            "profile": "{{profile}}",
            "result": "{{result}}",
            "outputPath": "{{outputPath}}",
            "durationMs": 125.0,
            "warnings": [],
            "errors": []
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string HostFailure(string kind, string message) =>
        $$"""
        {
          "value": null,
          "error": {
            "kind": "{{kind}}",
            "message": "{{message}}"
          },
          "message": "",
          "refreshHints": []
        }
        """;

    private static string InspectorSchemaListJson() =>
        """
        {
          "value": [
            {
              "componentType": {
                "stableId": "acacia.audio.AudioEmitter",
                "displayName": "Audio Emitter"
              },
              "displayName": "Audio Emitter",
              "source": "Generated",
              "allowMultiple": false,
              "properties": [
                {
                  "path": "gain",
                  "displayName": "Gain",
                  "kind": "Float",
                  "typeName": "f32",
                  "source": "Generated",
                  "isReadOnly": false,
                  "isNullable": false,
                  "group": null,
                  "tooltip": null,
                  "min": null,
                  "max": null,
                  "options": []
                }
              ]
            }
          ],
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string PropertyValueJson(string shape, string shapeValueJson) =>
        $$"""
        {
          "value": {
            "kind": "Value",
            "value": {
              "{{shape}}": {{shapeValueJson}}
            }
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static string InspectorContextJson() =>
        """
        {
          "value": {
            "nodes": ["root"],
            "components": [
              {
                "schema": {
                  "componentType": {
                    "stableId": "acacia.audio.AudioEmitter",
                    "displayName": "Audio Emitter"
                  },
                  "displayName": "Audio Emitter",
                  "source": "Generated",
                  "allowMultiple": false,
                  "properties": [
                    {
                      "path": "gain",
                      "displayName": "Gain",
                      "kind": "Float",
                      "typeName": "f32",
                      "source": "Generated",
                      "isReadOnly": false,
                      "isNullable": false,
                      "group": null,
                      "tooltip": null,
                      "min": null,
                      "max": null,
                      "options": []
                    }
                  ]
                },
                "properties": [
                  {
                    "schema": {
                      "path": "gain",
                      "displayName": "Gain",
                      "kind": "Float",
                      "typeName": "f32",
                      "source": "Generated",
                      "isReadOnly": false,
                      "isNullable": false,
                      "group": null,
                      "tooltip": null,
                      "min": null,
                      "max": null,
                      "options": []
                    },
                    "value": {
                      "kind": "Value",
                      "value": {
                        "float": 0.75
                      }
                    },
                    "hasMultipleValues": false,
                    "isOverridden": false
                  }
                ]
              }
            ]
          },
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    private static BuildProfile TestBuildProfile() =>
        new(
            new BuildProfileId("desktop-dev"),
            "Desktop Dev",
            BuildTarget.MacOS,
            BuildConfiguration.Debug,
            "build/player/macos",
            "assets/node-assets/main.node",
            Development: true,
            Aot: false);

    private static string HostSuccessWorldNodes() =>
        """
        {
          "value": [
            {
              "node": "world-root",
              "name": "Root",
              "parent": null,
              "siblingIndex": 0,
              "isActive": true
            }
          ],
          "error": null,
          "message": "",
          "refreshHints": []
        }
        """;

    // Internal, not private: the editor creates build processors through the
    // generated declarations, which must reach the type.
    internal sealed class SampleBuildProcessor : BuildProcessor
    {
        public static int PreprocessCalls { get; private set; }

        public static int PostprocessCalls { get; private set; }

        public override void OnPreprocessBuild(BuildProfile profile)
        {
            PreprocessCalls++;
        }

        public override void OnPostprocessBuild(BuildReport report)
        {
            PostprocessCalls++;
        }
    }

    internal sealed class SampleAssetPostprocessor : AssetPostprocessor
    {
        public static int ImportedCount { get; private set; }

        public override void OnPostprocessAllAssets(AssetChanges changes)
        {
            ImportedCount += changes.Changes.Count(change => change.Kind == AssetChangeKind.Imported);
        }
    }

    private sealed record StaticFacadeMember(string Name, Action Invoke);
}
