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
            IncrementalValuesProvider<DataAssetInfo?> dataProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetDataAssetInfo(ctx))
                .Where(static info => info != null);

            IncrementalValueProvider<ImmutableArray<DataAssetInfo?>> collected =
                dataProvider.Collect();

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
                typeId,
                symbol.IsAbstract,
                fields,
                GetProjectSettingsName(symbol));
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
            BehaviourRegistrationGenerator.TreeReferenceModel references)
        {
            ReferenceContractInfo? contract = references.Contract(field);
            if (contract == null || GeneratorTypes.IsDictionaryType(field.Type, out _, out _))
                return null;
            string reference = BehaviourRegistrationGenerator.GetDescriptorReferenceTypeJson(contract);
            bool collection = field.Type is IArrayTypeSymbol ||
                GeneratorTypes.IsListType(field.Type, out _) ||
                GeneratorTypes.IsHashSetType(field.Type, out _);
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
            if (type is INamedTypeSymbol named &&
                GeneratorTypes.IsExactEngineType(named.ConstructedFrom, "AssetRef") &&
                named.TypeArguments.Length == 1)
            {
                if (named.TypeArguments[0] is not INamedTypeSymbol assetType)
                    return FieldTypeJson.StringType;
                return FieldTypeJson.ForAssetRef(DescriptorKeys.AssetKey(assetType), GeneratorStrings.JsonString);
            }

            return null;
        }
    }

    internal sealed class DataAssetInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public string SimpleName { get; }
        public ulong TypeId { get; }
        public bool IsAbstract { get; }
        public List<DataFieldInfo> Fields { get; }
        public string? ProjectSettingsName { get; }

        public DataAssetInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            string simpleName,
            ulong typeId,
            bool isAbstract,
            List<DataFieldInfo> fields,
            string? projectSettingsName)
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            SimpleName = simpleName;
            TypeId = typeId;
            IsAbstract = isAbstract;
            Fields = fields;
            ProjectSettingsName = projectSettingsName;
        }
    }

    /// <summary>A manifest field: its name and its <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> tag.</summary>
    internal sealed class DataFieldInfo
    {
        public string Name { get; }

        public string TypeTagJson { get; }

        public DataFieldInfo(string name, string typeTagJson)
        {
            Name = name;
            TypeTagJson = typeTagJson;
        }
    }
}
