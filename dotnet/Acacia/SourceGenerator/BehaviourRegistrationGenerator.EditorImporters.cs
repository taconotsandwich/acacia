// Lists the asset importers an editor assembly declares with
// [AssetImporter] in its editor declaration table, so the import worker
// learns them without scanning the assembly or running its code.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorAssetsNamespace = EditorNamespace + ".Assets";
        private const int DefaultAssetImporterVersion = 0;
        private const string AssetImporterAttributeName = "AssetImporterAttribute";

        private sealed class EditorImporterModel : EditorDeclarationModel
        {
            public EditorImporterModel(
                string id,
                int version,
                string package,
                string[] extensions,
                string codeName,
                string? settingsSchemaJson
            )
            {
                Id = id;
                Version = version;
                Package = package;
                Extensions = extensions;
                CodeName = codeName;
                SettingsSchemaJson = settingsSchemaJson;
            }

            public string Id { get; }
            public int Version { get; }
            public string Package { get; }
            public string[] Extensions { get; }
            public string CodeName { get; }
            public string? SettingsSchemaJson { get; }
        }

        private static void AddEditorImporter(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> importerIds,
            INamedTypeSymbol type
        )
        {
            AttributeData? attribute = type.GetAttributes()
                .FirstOrDefault(candidate =>
                    candidate.AttributeClass is { Name: AssetImporterAttributeName } attributeClass
                    && attributeClass.ContainingNamespace?.ToDisplayString() == EditorAssetsNamespace
                );
            if (attribute is null)
                return;

            string name = type.ToDisplayString();
            INamedTypeSymbol? importerBase = compilation.GetTypeByMetadataName(
                EditorAssetsNamespace + ".AssetImporter"
            );
            string? error = null;
            if (importerBase is null || !InheritsFrom(type, importerBase))
                error = $"Asset importer '{name}' must derive from Acacia.Editor.Assets.AssetImporter.";
            else if (type.IsAbstract)
                error = $"Asset importer '{name}' must not be abstract.";
            else if (IsInGenericType(type))
                error = $"Asset importer '{name}' must not be generic.";
            else if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                error =
                    $"Asset importer '{name}' must be visible to its assembly; it cannot be a private or protected "
                    + "nested type.";
            else if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                error = $"Asset importer '{name}' must have a public or internal parameterless constructor.";

            EditorImporterModel? model = error is null
                ? ReadEditorImporter(compilation, scan, attribute, type, importerBase!, importerIds, out error)
                : null;
            if (model is null)
            {
                if (error is not null)
                    ReportEditorDeclaration(scan, type, error);
                return;
            }

            importerIds.Add(model.Id);
            scan.Importers.Add(scan.Owned(model, type));
        }

        // The importer the attribute declares on `type`, or null with why its
        // data cannot declare one.
        private static EditorImporterModel? ReadEditorImporter(
            Compilation compilation,
            EditorDeclarationScan scan,
            AttributeData attribute,
            INamedTypeSymbol type,
            INamedTypeSymbol importerBase,
            HashSet<string> importerIds,
            out string? error
        )
        {
            string? id =
                attribute.ConstructorArguments.Length == 1 ? attribute.ConstructorArguments[0].Value as string : null;
            int version = DefaultAssetImporterVersion;
            var extensions = new List<string>();
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == "Version" && argument.Value.Value is int value)
                    version = value;
                else if (argument.Key == "Extensions" && argument.Value.Kind == TypedConstantKind.Array)
                    extensions.AddRange(
                        argument.Value.Values.Select(element => element.Value as string ?? string.Empty)
                    );
            }

            string package = (compilation.AssemblyName ?? string.Empty).ToLowerInvariant();
            var normalized = new List<string>();
            error = null;
            if (id is null || id.Length == 0 || !IsCanonicalImporterToken(id))
                error = $"[AssetImporter] id '{id}' must be nonempty lowercase letters, digits, '-', '_', '.' or ':'.";
            else if (importerIds.Contains(id))
                error = $"[AssetImporter] id '{id}' is already declared in this assembly.";
            else if (version < 0)
                error = $"[AssetImporter] '{id}' version {version} must be non-negative.";
            else if (extensions.Count == 0)
                error = $"[AssetImporter] '{id}' must own at least one extension.";
            else if (package.Length == 0 || !IsCanonicalImporterToken(package))
                error =
                    $"[AssetImporter] '{id}' is declared in assembly '{compilation.AssemblyName}', whose lowercase "
                    + "name is not a valid importer package; use letters, digits, '-', '_', '.' or ':'.";

            if (error is not null)
                return null;

            foreach (string extension in extensions)
            {
                // Matches `acacia_asset::normalize_importer_extension`: strip at most one
                // leading `.`, allow non-empty ASCII letters/digits/'-'/'_', and lowercase.
                string bare = extension.StartsWith(".", StringComparison.Ordinal) ? extension.Substring(1) : extension;
                string lower = bare.ToLowerInvariant();
                if (bare.Length == 0 || !bare.All(c => c < 128 && (char.IsLetterOrDigit(c) || c == '-' || c == '_')))
                    error =
                        $"[AssetImporter] '{id}' extension '{extension}' must be letters, digits, '-' or '_' after an "
                        + "optional leading '.'.";
                else if (normalized.Contains(lower))
                    error = $"[AssetImporter] '{id}' declares extension '{lower}' more than once.";
                if (error is not null)
                    return null;
                normalized.Add(lower);
            }

            normalized.Sort(StringComparer.Ordinal);
            if (!TryBuildImporterSettingsSchema(compilation, scan, type, importerBase, out string? settingsSchemaJson))
                return null;
            return new EditorImporterModel(
                id!,
                version,
                package,
                normalized.ToArray(),
                type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                settingsSchemaJson
            );
        }

        private static bool IsCanonicalImporterToken(string value) =>
            value.All(c =>
                (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.' || c == ':'
            );

        private static void AppendEditorImporters(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorImporterModel importer in scan.Importers)
            {
                string extensions = string.Join(
                    ", ",
                    importer.Extensions.Select(extension => SymbolDisplay.FormatLiteral(extension, true))
                );
                sb.Append(TableCall(importer))
                    .Append("Importer<")
                    .Append(importer.CodeName)
                    .Append(">(new global::Acacia.Editor.Assets.AssetImporterDescriptor(")
                    .Append(SymbolDisplay.FormatLiteral(importer.Id, true))
                    .Append(", ")
                    .Append(
                        SymbolDisplay.FormatLiteral(
                            importer.Version.ToString(System.Globalization.CultureInfo.InvariantCulture),
                            true
                        )
                    )
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(importer.Package, true))
                    .Append(", ")
                    .Append("new string[] { ")
                    .Append(extensions)
                    .Append(" }), ")
                    .Append("static () => new ")
                    .Append(importer.CodeName)
                    .Append("()");
                if (importer.SettingsSchemaJson is not null)
                    sb.Append(", ").Append(SymbolDisplay.FormatLiteral(importer.SettingsSchemaJson, true));
                sb.AppendLine(");");
            }
        }
    }
}
