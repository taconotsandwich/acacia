using System.Text.Json;
using Acacia.Shared;

namespace Acacia.Weaver.Passes;

public sealed partial class ImportFacadePass
{
    private const int ImportedManifestSchema = 0;

    private static string BuildImportedEcsManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(
            new
            {
                schemaVersion = ImportedManifestSchema,
                referenceTypes = Array.Empty<object>(),
                types = models
                    .OrderBy(model => model.FullName, StringComparer.Ordinal)
                    .Select(model => new
                    {
                        fullName = model.FullName,
                        typeId = model.TypeId,
                        fixedFields = Array.Empty<object>(),
                        dynamicFields = Array.Empty<object>(),
                        aggregateFields = Array.Empty<object>(),
                    }),
            }
        );
    }

    private static string BuildImportedBehaviorManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(
            new
            {
                schemaVersion = ImportedManifestSchema,
                behaviors = models
                    .OrderBy(model => model.FullName, StringComparer.Ordinal)
                    .Select(model => new
                    {
                        fullName = model.FullName,
                        name = model.Type.Name,
                        typeId = model.TypeId,
                        callbackMask = model.CallbackMask,
                        dimension = model.Dimension,
                    }),
            }
        );
    }

    private static string BuildImportedDescriptorManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(
            new
            {
                schemaVersion = ImportedManifestSchema,
                components = models
                    .OrderBy(model => model.FullName, StringComparer.Ordinal)
                    .Select(model =>
                    {
                        string key = "script://GameAssembly/" + model.FullName;
                        return new
                        {
                            id = DescriptorIdContract.DescriptorId(key),
                            key,
                            name = model.Type.Name,
                            displayName = model.Type.Name,
                            category = "scripting",
                            icon = model
                                .Type.CustomAttributes.FirstOrDefault(attribute =>
                                    attribute.AttributeType.FullName == "Acacia.Engine.IconAttribute"
                                )
                                ?.ConstructorArguments.FirstOrDefault()
                                .Value as string
                                ?? Acacia.Tooling.EditorIcons.Script,
                            dimension = Acacia.Shared.ScriptDimensionContract.DescriptorDimension(model.Dimension),
                            classification = new
                            {
                                authoring = true,
                                runtimeOnly = false,
                                hidden = false,
                                serializable = true,
                                scriptVisible = true,
                            },
                            required = model.RequiredComponents.Select(required => new
                            {
                                id = DescriptorIdContract.DescriptorId(required.DescriptorKey),
                                key = required.DescriptorKey,
                            }),
                            fields = Array.Empty<object>(),
                        };
                    }),
            }
        );
    }
}
