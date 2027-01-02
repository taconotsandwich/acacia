// Roslyn incremental source generator that discovers concrete AcaciaDataAsset
// subclasses and emits managed/native data type registration.

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public partial class DataAssetGenerator : IIncrementalGenerator
    {
        private const string DataBaseName = "AcaciaDataAsset";
        private const int DataManifestSchema = 0;

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<DataAssetInfo?> dataProvider = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetDataAssetInfo(ctx)
                )
                .Where(static info => info != null);

            ReportSettingsWrites(context);

            IncrementalValueProvider<ImmutableArray<DataAssetInfo?>> collected = dataProvider.Collect();

            context.RegisterSourceOutput(collected, static (spc, items) =>
            {
                List<DataAssetInfo> dataAssets = new List<DataAssetInfo>();
                foreach (DataAssetInfo? item in items)
                {
                    if (item != null)
                    {
                        dataAssets.Add(item);
                    }
                }

                spc.AddSource("DataRegistration.g.cs", SourceText.From(BuildRegistration(dataAssets), Encoding.UTF8));
                spc.AddSource("DataAssetManifest.g.cs", SourceText.From(BuildManifest(dataAssets), Encoding.UTF8));
            });
        }

        private static DataAssetInfo? GetDataAssetInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (!GeneratorTypes.InheritsFrom(symbol, DataBaseName))
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = symbol.CanonicalName();
            ulong typeId = GeneratorTypes.TypeId(fullyQualifiedName);

            List<DataFieldInfo> fields = CollectFields(symbol, ctx.SemanticModel.Compilation);

            return new DataAssetInfo(
                fullyQualifiedName,
                codeQualifiedName,
                symbol.Name,
                DescriptorKeys.AssetKey(symbol),
                typeId,
                symbol.IsAbstract,
                fields,
                GetProjectSettingsName(symbol)
            );
        }

        // The manifest fields of a data class, each with its <c>{"kind":...}</c> type tag: the
        // scalar, vector, array and asset reference fields, [Reference] fields, a nested plain
        // class, and an array or List of one. The tree codec loads the asset; the manifest
        // describes what the editor's inspector edits.
        private static List<DataFieldInfo> CollectFields(INamedTypeSymbol owner, Compilation compilation)
        {
            List<DataFieldInfo> fields = new List<DataFieldInfo>();
            BehaviourRegistrationGenerator.TreeReferenceModel? references = null;
            foreach (IFieldSymbol field in GetDataFields(owner, compilation))
            {
                if (BehaviourRegistrationGenerator.TreeReferenceModel.IsReference(field))
                {
                    references ??= new BehaviourRegistrationGenerator.TreeReferenceModel(compilation);
                    string? reference = ReferenceTypeTagJson(field, references);
                    if (reference != null)
                        fields.Add(new DataFieldInfo(field.Name, reference));
                    continue;
                }

                string? tag = GetFieldTypeTagJson(field.Type);
                if (tag != null)
                {
                    fields.Add(new DataFieldInfo(field.Name, tag));
                    continue;
                }

                // Check the collection (array / List<T>) shape first: a List<T> is itself a class
                // with a public parameterless ctor, so it would otherwise match AsNestedClass.
                if (AsNestedClassElement(field.Type, compilation) != null)
                {
                    fields.Add(new DataFieldInfo(field.Name, FieldTypeJson.TableArrayType));
                    continue;
                }

                if (AsNestedClass(field.Type, compilation) != null)
                    fields.Add(new DataFieldInfo(field.Name, FieldTypeJson.TableType));
            }

            return fields;
        }

        // A [Reference] field's type tag: the reference contract, with the implementations the
        // inspector's type picker lists, or an array of it for a collection of references. Null
        // for a field the reference model rejects (the tree codec reports it) and for a
        // dictionary of references, which the manifest does not describe.
        private static string? ReferenceTypeTagJson(
            IFieldSymbol field,
            BehaviourRegistrationGenerator.TreeReferenceModel references
        )
        {
            ReferenceContractInfo? contract = references.Contract(field);
            if (contract == null || GeneratorTypes.IsDictionaryType(field.Type, out _, out _))
                return null;
            string reference = BehaviourRegistrationGenerator.GetDescriptorReferenceTypeJson(contract);
            bool collection =
                field.Type is IArrayTypeSymbol
                || GeneratorTypes.IsListType(field.Type, out _)
                || GeneratorTypes.IsHashSetType(field.Type, out _);
            return collection ? FieldTypeJson.ForArray(reference) : reference;
        }

        // A bindable nested-table field type: a concrete (non-abstract) class with a parameterless
        // constructor the generated code can call, excluding string and the engine value types
        // handled above. Records/POCOs authored alongside the data asset qualify; structs and
        // abstract types do not.
        private static INamedTypeSymbol? AsNestedClass(ITypeSymbol type, Compilation compilation)
        {
            if (type is not INamedTypeSymbol named)
                return null;
            if (named.TypeKind != TypeKind.Class)
                return null;
            if (named.SpecialType == SpecialType.System_String || named.SpecialType == SpecialType.System_Object)
                return null;
            if (named.IsAbstract)
                return null;
            // A generic collection (List<T>, etc.) is not itself a nested table; it is handled by
            // AsNestedClassElement when its element type binds.
            if (named.IsGenericType)
                return null;
            if (!GeneratorTypes.HasCallableParameterlessConstructor(named, compilation))
                return null;
            return named;
        }

        // The element type of an array/List<T> field whose elements are bindable nested classes,
        // or null when the field is not such a collection.
        private static INamedTypeSymbol? AsNestedClassElement(ITypeSymbol type, Compilation compilation)
        {
            if (type is IArrayTypeSymbol array)
                return AsNestedClass(array.ElementType, compilation);

            if (GeneratorTypes.IsListType(type, out ITypeSymbol? listElement))
                return AsNestedClass(listElement!, compilation);

            return null;
        }

        /// <summary>
        /// Field type tag JSON for the harvested data-asset schema, mirroring the
        /// <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> encoding the editor
        /// inspector already edits: enums, the scalar and vector types, arrays of
        /// long/int/float/string and asset references. Returns <c>null</c> for any other
        /// type; <see cref="CollectFields"/> tags nested-table and array-of-tables fields.
        /// </summary>
        private static string? GetFieldTypeTagJson(ITypeSymbol type)
        {
            if (type.TypeKind == TypeKind.Enum && type is INamedTypeSymbol enumType)
            {
                List<string> variants = new List<string>();
                foreach (ISymbol member in enumType.GetMembers())
                {
                    if (member is IFieldSymbol enumMember && enumMember.HasConstantValue)
                    {
                        variants.Add(enumMember.Name);
                    }
                }
                return FieldTypeJson.ForEnum(GeneratorStrings.JsonStringArray(variants));
            }

            string? scalar = FieldTypeJson.ForScalar(ScalarCategory(type));
            if (scalar != null)
                return scalar;

            if (type is IArrayTypeSymbol arrayType)
            {
                string? element = ElementTypeTagJson(arrayType.ElementType);
                if (element != null)
                {
                    return FieldTypeJson.ForArray(element);
                }
            }

            // AssetRef<T> harvests as the typed `assetRef` variant of
            // acacia_api_desc::FieldType, carrying the target asset's catalog key so
            // the editor's reference picker can kind-filter against T without
            // wrapper-name aliases.
            if (
                type is INamedTypeSymbol named
                && GeneratorTypes.IsExactEngineType(named.ConstructedFrom, "AssetRef")
                && named.TypeArguments.Length == 1
            )
            {
                if (named.TypeArguments[0] is not INamedTypeSymbol assetType)
                    return FieldTypeJson.StringType;
                return FieldTypeJson.ForAssetRef(DescriptorKeys.AssetKey(assetType), GeneratorStrings.JsonString);
            }

            return null;
        }

        /// <summary>The four array element types the manifest tags (long/int/float/string).</summary>
        private static string? ElementTypeTagJson(ITypeSymbol elementType) =>
            elementType.SpecialType switch
            {
                SpecialType.System_Int64
                or SpecialType.System_Int32
                or SpecialType.System_Single
                or SpecialType.System_String => FieldTypeJson.ForScalar(ScalarCategory(elementType)),
                _ => null,
            };

        /// <summary>
        /// The serialization category (<c>int</c>, <c>float</c>, <c>Vector3</c>, ...) of a
        /// scalar data field type, or null. Vectors match by simple name.
        /// </summary>
        private static string? ScalarCategory(ITypeSymbol type) =>
            type.SpecialType switch
            {
                SpecialType.System_Int32 => "int",
                SpecialType.System_Single => "float",
                SpecialType.System_Double => "double",
                SpecialType.System_Boolean => "bool",
                SpecialType.System_Int64 => "long",
                SpecialType.System_Byte => "byte",
                SpecialType.System_String => "string",
                _ => type.Name switch
                {
                    "Vector2" or "Vector3" or "Vector4" or "Quaternion" => type.Name,
                    _ => null,
                },
            };

        /// <summary>
        /// The fields the manifest describes: <see cref="GeneratorFields"/> over the type and its
        /// bases below <c>AcaciaDataAsset</c>, less those code outside the type cannot reach.
        /// </summary>
        private static IEnumerable<IFieldSymbol> GetDataFields(INamedTypeSymbol symbol, Compilation compilation) =>
            GeneratorFields
                .Collect(symbol, compilation.Assembly, type => GeneratorTypes.IsExactEngineType(type, DataBaseName))
                .Where(field => compilation.IsSymbolAccessibleWithin(field, compilation.Assembly));

        private static string? GetProjectSettingsName(INamedTypeSymbol symbol)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (!GeneratorTypes.IsExactEngineType(attr.AttributeClass, "ProjectSettingsAttribute"))
                    continue;

                if (attr.ConstructorArguments.Length == 1 && attr.ConstructorArguments[0].Value is string name)
                {
                    return name;
                }
            }

            return null;
        }

        private static string BuildRegistration(List<DataAssetInfo> dataAssets)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.Collections.Generic;");
            sb.AppendLine("using System.Runtime.CompilerServices;");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine("using Acacia.Engine.CompilerServices;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class DataRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void RegisterManagedDataTypes()");
            sb.AppendLine("        {");
            sb.AppendLine("            if (!ScriptRuntime.IsInEditorPluginContext)");
            sb.AppendLine("                RegisterManagedTypes();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");
            sb.AppendLine("            RegisterManagedTypes();");
            foreach (DataAssetInfo d in dataAssets)
            {
                if (d.IsAbstract)
                    continue;
                sb.AppendLine(
                    $"            ScriptRuntime.RegisterDataType(0x{d.TypeId:X16}UL, \""
                        + $"{GeneratorStrings.LiteralBody(d.TypeName)}\");"
                );
            }
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        private static void RegisterManagedTypes()");
            sb.AppendLine("        {");
            foreach (DataAssetInfo d in dataAssets)
            {
                sb.AppendLine(
                    "            global::Acacia.Engine.CompilerServices.DataAssetRegistration"
                        + $".RegisterDataAssetType<{d.CodeQualifiedName}>(\""
                        + $"{GeneratorStrings.LiteralBody(d.TypeName)}\");"
                );
                if (d.IsAbstract)
                    continue;

                sb.AppendLine("            DataBridge.RegisterDataType(");
                sb.AppendLine($"                0x{d.TypeId:X16}UL,");
                sb.AppendLine($"                \"{GeneratorStrings.LiteralBody(d.TypeName)}\",");
                sb.AppendLine($"                typeof({d.CodeQualifiedName}),");
                sb.AppendLine($"                static () => new {d.CodeQualifiedName}(),");
                sb.AppendLine("                static (instance, fields) =>");
                sb.AppendLine("                {");
                sb.AppendLine($"                    var value = ({d.CodeQualifiedName})instance;");
                sb.AppendLine(
                    "                    global::Acacia.Engine.CompilerServices.TreeSerializer"
                        + ".ReadDataAsset(ref value, fields);"
                );
                sb.AppendLine("                });");
                if (d.ProjectSettingsName != null)
                {
                    sb.AppendLine(
                        "            global::Acacia.Engine.CompilerServices.DataAssetRegistration"
                            + $".RegisterProjectSettings<{d.CodeQualifiedName}>(\""
                            + $"{GeneratorStrings.LiteralBody(d.ProjectSettingsName)}\", \""
                            + $"{GeneratorStrings.LiteralBody(d.TypeName)}\");"
                    );
                }
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        /// <summary>
        /// Emit the baked <c>Acacia.Generated.DataAssetManifest.Json</c> constant
        /// describing every concrete data-asset type and its harvestable fields.
        /// The shipped metadata compiler reads this constant from the compiled DLL
        /// and writes <c>data_manifest.json</c> so the
        /// editor can render a typed, editable inspector for <c>.acaciadata</c> assets.
        /// Abstract bases are excluded — only instantiable types carry a TOML type
        /// header. The constant is always emitted (an empty <c>types</c> array when a
        /// project has no data assets) so metadata extraction never special-cases its absence.
        /// </summary>
        private static string BuildManifest(List<DataAssetInfo> dataAssets)
        {
            string manifestJson = BuildManifestJson(dataAssets);

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class DataAssetManifest");
            sb.AppendLine("    {");
            sb.AppendLine($"        internal const string Json = {GeneratorStrings.Quote(manifestJson)};");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildManifestJson(List<DataAssetInfo> dataAssets)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"schemaVersion\":");
            sb.Append(DataManifestSchema);
            sb.Append(",\"types\":[");
            bool firstType = true;
            foreach (DataAssetInfo d in dataAssets)
            {
                if (d.IsAbstract)
                    continue;
                if (!firstType)
                    sb.Append(',');
                firstType = false;

                sb.Append('{');
                sb.Append("\"fullName\":");
                sb.Append(GeneratorStrings.JsonString(d.FullyQualifiedName));
                sb.Append(",\"name\":");
                sb.Append(GeneratorStrings.JsonString(d.SimpleName));
                sb.Append(",\"typeId\":");
                sb.Append(d.TypeId.ToString(System.Globalization.CultureInfo.InvariantCulture));
                sb.Append(",\"fields\":[");
                for (int i = 0; i < d.Fields.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    DataFieldInfo f = d.Fields[i];
                    sb.Append("{\"name\":");
                    sb.Append(GeneratorStrings.JsonString(f.Key));
                    // The tree codec keys each field by its name in snake_case, and the
                    // manifest names the field by that key. Emit the key explicitly so the
                    // editor write path keys off the manifest, not an inferred convention.
                    sb.Append(",\"tomlKey\":");
                    sb.Append(GeneratorStrings.JsonString(f.Key));
                    sb.Append(",\"type\":");
                    sb.Append(f.TypeTagJson);
                    sb.Append('}');
                }
                sb.Append("]}");
            }
            sb.Append("]}");
            return sb.ToString();
        }
    }
}
