using System.Reflection;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Persistence;
using Acacia.Editor.Reflection;
using Acacia.Editor.World;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Persistence;
using Xunit;
using EditorLauncher = Acacia.Editor.Launcher.Launcher;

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
          "refresh_hints": []
        }
        """;

    private static string HostSuccessString(string value) =>
        $$"""
        {
          "value": { "String": "{{value}}" },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessBool(bool value) =>
        $$"""
        {
          "value": { "Bool": {{value.ToString().ToLowerInvariant()}} },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessStringList(params string[] values)
    {
        var listJson = string.Join(
            ", ",
            values.Select(value => $$"""{ "String": "{{value}}" }"""));
        return $$"""
        {
          "value": { "List": [{{listJson}}] },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;
    }

    private static string HostSuccessEnginePackageState() =>
        """
        {
          "value": {
            "Object": {
              "requested": { "List": [{ "String": "acacia-ui" }] },
              "enabled": { "List": [{ "String": "acacia-core" }, { "String": "acacia-ui" }] },
              "packages": {
                "List": [
                  {
                    "Object": {
                      "id": { "String": "acacia-core" },
                      "displayName": { "String": "Acacia Core" },
                      "description": { "String": "Core package." },
                      "required": { "Bool": true },
                      "requires": { "List": [] },
                      "requested": { "Bool": false },
                      "enabled": { "Bool": true }
                    }
                  },
                  {
                    "Object": {
                      "id": { "String": "acacia-ui" },
                      "displayName": { "String": "UI" },
                      "description": { "String": "UI package." },
                      "required": { "Bool": false },
                      "requires": { "List": [{ "String": "acacia-input" }] },
                      "requested": { "Bool": true },
                      "enabled": { "Bool": true }
                    }
                  }
                ]
              }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessEnginePackageSelection() =>
        """
        {
          "value": {
            "Object": {
              "requested": { "List": [{ "String": "acacia-ui" }] },
              "enabled": { "List": [{ "String": "acacia-core" }, { "String": "acacia-ui" }] }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessAssetRefreshResult(
        int assetCount,
        int staleCount,
        int importedCount) =>
        $$"""
        {
          "value": {
            "Object": {
              "assetCount": { "I64": {{assetCount}} },
              "staleCount": { "I64": {{staleCount}} },
              "importedCount": { "I64": {{importedCount}} }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessWorldDocument(string path, string name) =>
        $$"""
        {
          "value": {
            "Object": {
              "id": { "String": "{{path}}" },
              "path": { "String": "{{path}}" },
              "name": { "String": "{{name}}" }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessImporterList() =>
        HostSuccessImporterList(AssetImporterDescriptor.VersionV1);

    private static string HostSuccessImporterList(int? version)
    {
        var versionField = version.HasValue
            ? $",\n                  \"version\": {{ \"U64\": {version.Value} }}"
            : string.Empty;
        return $$"""
        {
          "value": {
            "List": [
              {
                "Object": {
                  "id": { "String": "copy" },
                  "displayName": { "String": "copy" },
                  "extensions": { "List": [{ "String": "txt" }] }{{versionField}}
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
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
            "Object": {
              "profile": { "String": "{{profile}}" },
              "result": { "String": "{{result}}" },
              "outputPath": { "String": "{{outputPath}}" },
              "durationMs": { "F64": 125.0 },
              "warnings": { "List": [] },
              "errors": { "List": [] }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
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
          "refresh_hints": []
        }
        """;

    private static string InspectorSchemaListJson() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "componentType": {
                    "Object": {
                      "stableId": { "String": "acacia.audio.AudioEmitter" },
                      "displayName": { "String": "Audio Emitter" }
                    }
                  },
                  "displayName": { "String": "Audio Emitter" },
                  "source": { "String": "Generated" },
                  "allowMultiple": { "Bool": false },
                  "properties": {
                    "List": [
                      {
                        "Object": {
                          "path": { "String": "gain" },
                          "displayName": { "String": "Gain" },
                          "kind": { "String": "Float" },
                          "typeName": { "String": "f32" },
                          "source": { "String": "Generated" },
                          "isReadOnly": { "Bool": false },
                          "isNullable": { "Bool": false },
                          "group": "Null",
                          "tooltip": "Null",
                          "min": "Null",
                          "max": "Null",
                          "options": { "List": [] }
                        }
                      }
                    ]
                  }
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string PropertyValueJson(string kind, string fieldName, string fieldValueJson) =>
        $$"""
        {
          "value": {
            "Object": {
              "kind": { "String": "{{kind}}" },
              "{{fieldName}}": {{fieldValueJson}}
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string InspectorContextJson() =>
        """
        {
          "value": {
            "Object": {
              "nodes": { "List": [{ "String": "root" }] },
              "components": {
                "List": [
                  {
                    "Object": {
                      "schema": {
                        "Object": {
                          "componentType": {
                            "Object": {
                              "stableId": { "String": "acacia.audio.AudioEmitter" },
                              "displayName": { "String": "Audio Emitter" }
                            }
                          },
                          "displayName": { "String": "Audio Emitter" },
                          "source": { "String": "Generated" },
                          "allowMultiple": { "Bool": false },
                          "properties": {
                            "List": [
                              {
                                "Object": {
                                  "path": { "String": "gain" },
                                  "displayName": { "String": "Gain" },
                                  "kind": { "String": "Float" },
                                  "typeName": { "String": "f32" },
                                  "source": { "String": "Generated" },
                                  "isReadOnly": { "Bool": false },
                                  "isNullable": { "Bool": false },
                                  "group": "Null",
                                  "tooltip": "Null",
                                  "min": "Null",
                                  "max": "Null",
                                  "options": { "List": [] }
                                }
                              }
                            ]
                          }
                        }
                      },
                      "properties": {
                        "List": [
                          {
                            "Object": {
                              "schema": {
                                "Object": {
                                  "path": { "String": "gain" },
                                  "displayName": { "String": "Gain" },
                                  "kind": { "String": "Float" },
                                  "typeName": { "String": "f32" },
                                  "source": { "String": "Generated" },
                                  "isReadOnly": { "Bool": false },
                                  "isNullable": { "Bool": false },
                                  "group": "Null",
                                  "tooltip": "Null",
                                  "min": "Null",
                                  "max": "Null",
                                  "options": { "List": [] }
                                }
                              },
                              "value": {
                                "Object": {
                                  "kind": { "String": "Double" },
                                  "doubleValue": { "F64": 0.75 }
                                }
                              },
                              "hasMultipleValues": { "Bool": false },
                              "isOverridden": { "Bool": false }
                            }
                          }
                        ]
                      }
                    }
                  }
                ]
              }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static InspectorContext EmptyInspectorContext() =>
        new(Array.Empty<NodeRef>(), Array.Empty<InspectorComponentState>());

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

    private static BuildReport TestBuildReport(BuildProfileId profile) =>
        new(
            profile,
            BuildResultKind.Succeeded,
            "build/player/macos",
            TimeSpan.FromMilliseconds(125),
            Array.Empty<string>(),
            Array.Empty<string>());

    private static string HostSuccessWorldNodes() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "node": { "String": "world-root" },
                  "name": { "String": "Root" },
                  "parent": "Null",
                  "siblingIndex": { "I64": 0 },
                  "isActive": { "Bool": true }
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private sealed class SampleBuildProcessor : BuildProcessor
    {
        public static int PreprocessCalls { get; private set; }

        public static int PostprocessCalls { get; private set; }

        public static void Reset()
        {
            PreprocessCalls = 0;
            PostprocessCalls = 0;
        }

        public override void OnPreprocessBuild(BuildProfile profile)
        {
            PreprocessCalls++;
        }

        public override void OnPostprocessBuild(BuildReport report)
        {
            PostprocessCalls++;
        }
    }

    private sealed class SampleManagedImporter : AssetImporter
    {
        public static AssetId OutputAsset { get; set; } = AssetId.New();

        public override AssetImporterDescriptor Descriptor =>
            new(
                "managed-sample",
                "Managed Sample",
                new[] { "managed" },
                AssetImporterDescriptor.VersionV1);

        public override void Import(AssetImportContext context)
        {
            context.AddDependency("assets/shared.dep");
            context.SetMetadata("color", "red");
            context.AddOutput(new ImportedAssetOutput(OutputAsset, context.SourcePath, "ManagedSample"));
        }
    }

    private sealed class UnsupportedVersionManagedImporter : AssetImporter
    {
        public override AssetImporterDescriptor Descriptor =>
            new("unsupported-version", "Unsupported Version", new[] { "unsupported" }, 99);

        public override void Import(AssetImportContext context)
        {
        }
    }

    private sealed class RecordingAssetPostprocessor : AssetPostprocessor
    {
        public static List<string> Preprocessed { get; } = new();

        public static List<AssetId> Postprocessed { get; } = new();

        public static List<IReadOnlyList<AssetChangeEvent>> Batches { get; } = new();

        public static void Reset()
        {
            Preprocessed.Clear();
            Postprocessed.Clear();
            Batches.Clear();
        }

        public override void OnPreprocessAsset(string path)
        {
            Preprocessed.Add(path);
        }

        public override void OnPostprocessAsset(AssetInfo asset)
        {
            Postprocessed.Add(asset.Id);
        }

        public override void OnPostprocessAllAssets(IReadOnlyList<AssetChangeEvent> changes)
        {
            Batches.Add(changes.ToArray());
        }
    }

    private sealed class ThrowingAssetPostprocessor : AssetPostprocessor
    {
        public override void OnPreprocessAsset(string path)
        {
            throw new InvalidOperationException("preprocess failed");
        }
    }

    private sealed class ThrowingPostprocessAssetPostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAsset(AssetInfo asset)
        {
            throw new InvalidOperationException("postprocess failed");
        }
    }

    private sealed record StaticFacadeMember(string Name, Action Invoke);
}
