// Roslyn incremental source generator that discovers concrete AcaciaData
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
        private const string DataBaseName = "AcaciaData";
        private const int DataManifestSchemaV1 = 1;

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

            // Distinct nested plain-class types reachable from this asset's fields (transitively).
            // Keyed by code-qualified name so a type shared across fields emits one populate helper.
            Dictionary<string, NestedTypeInfo> nestedTypes = new Dictionary<string, NestedTypeInfo>();
            List<DataFieldInfo> fields = CollectFields(symbol, nestedTypes, ctx.SemanticModel.Compilation);

            return new DataAssetInfo(
                fullyQualifiedName,
                codeQualifiedName,
                symbol.Name,
                typeId,
                symbol.IsAbstract,
                fields,
                new List<NestedTypeInfo>(nestedTypes.Values),
                GetProjectSettingsName(symbol));
        }

        // Gather the bindable fields of a data class. Scalar/vector/array fields carry a conversion
        // expression; a field whose type is a nested plain class (or an array/List of one) is bound
        // through a generated populate helper, and the nested type is registered (recursively) in
        // <paramref name="nestedTypes"/>. Every emitted field also carries a manifest type tag
        // (the <c>{"kind":...}</c> schema encoding) so the harvested data-asset manifest describes
        // exactly the fields the runtime populate path binds.
        private static List<DataFieldInfo> CollectFields(
            INamedTypeSymbol owner, Dictionary<string, NestedTypeInfo> nestedTypes, Compilation compilation)
        {
            List<DataFieldInfo> fields = new List<DataFieldInfo>();
            int fieldIndex = 0;
            foreach (IFieldSymbol field in GetDataFields(owner, compilation))
            {
                // A base field whose name a non-bound derived field takes is reached through a cast.
                string? ownerCast = GeneratorFields.FindHidingField(owner, field) == null
                    ? null
                    : field.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                // The conversion template may bake a per-field temporary name (e.g. the
                // AssetRef TryParse `out var`), so each field gets a unique index. Increment
                // for every candidate, converted or not, so the index stays stable
                // regardless of which are dropped. Each type's fields are emitted in their
                // own populate method, so restarting at 0 per collection keeps the
                // temporaries unique within that scope.
                int index = fieldIndex++;
                string? conversion = GetConversionExpression(field.Type, index);
                if (conversion != null)
                {
                    // A scalar/vector/array reaches here only when the conversion succeeded, so the
                    // matching type tag is always non-null; the manifest never promises a field that
                    // cannot load.
                    fields.Add(DataFieldInfo.Scalar(field.Name, conversion, GetFieldTypeTagJson(field.Type), ownerCast));
                    continue;
                }

                // Check the collection (array / List<T>) shape first: a List<T> is itself a class
                // with a public parameterless ctor, so it would otherwise match AsNestedClass.
                INamedTypeSymbol? element = AsNestedClassElement(field.Type, compilation, out bool isList);
                if (element != null)
                {
                    RegisterNested(element, nestedTypes, compilation);
                    fields.Add(DataFieldInfo.TableArray(field.Name, NestedCode(element), isList, ownerCast));
                    continue;
                }

                INamedTypeSymbol? nested = AsNestedClass(field.Type, compilation);
                if (nested != null)
                {
                    RegisterNested(nested, nestedTypes, compilation);
                    fields.Add(DataFieldInfo.Table(field.Name, NestedCode(nested), ownerCast));
                    continue;
                }

                // Unrecognized field type: skipped, matching the existing flat-field behavior, so
                // the manifest never promises a field the runtime cannot bind.
            }

            return fields;
        }

        private static void RegisterNested(
            INamedTypeSymbol nested, Dictionary<string, NestedTypeInfo> nestedTypes, Compilation compilation)
        {
            string code = NestedCode(nested);
            if (nestedTypes.ContainsKey(code))
                return;

            // Reserve the slot before recursing so a self/mutually referential nested type
            // (rare, but possible) does not loop forever.
            nestedTypes[code] = new NestedTypeInfo(code, new List<DataFieldInfo>());
            List<DataFieldInfo> nestedFields = CollectFields(nested, nestedTypes, compilation);
            nestedTypes[code] = new NestedTypeInfo(code, nestedFields);
        }

        private static string NestedCode(INamedTypeSymbol type) =>
            type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);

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
        private static INamedTypeSymbol? AsNestedClassElement(ITypeSymbol type, Compilation compilation, out bool isList)
        {
            isList = false;

            if (type is IArrayTypeSymbol array)
                return AsNestedClass(array.ElementType, compilation);

            if (GeneratorTypes.IsListType(type, out ITypeSymbol? listElement))
            {
                isList = true;
                return AsNestedClass(listElement!, compilation);
            }

            return null;
        }

        private static string? GetConversionExpression(ITypeSymbol type, int fieldIndex)
        {
            if (type.TypeKind == TypeKind.Enum)
            {
                string enumName = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                return "DataValueReader.ToEnum<" + enumName + ">({0})";
            }

            switch (type.SpecialType)
            {
                case SpecialType.System_Int32:
                    return "Convert.ToInt32({0})";
                case SpecialType.System_Single:
                    return "Convert.ToSingle({0})";
                case SpecialType.System_Double:
                    return "Convert.ToDouble({0})";
                case SpecialType.System_Boolean:
                    return "Convert.ToBoolean({0})";
                case SpecialType.System_Int64:
                    return "Convert.ToInt64({0})";
                case SpecialType.System_Byte:
                    return "Convert.ToByte({0})";
                case SpecialType.System_String:
                    return "Convert.ToString({0}) ?? \"\"";
            }

            string typeName = type.Name;

            switch (typeName)
            {
                case "Vector2":
                    return "DataValueReader.ToVector2({0})";
                case "Vector3":
                    return "DataValueReader.ToVector3({0})";
                case "Vector4":
                    return "DataValueReader.ToVector4({0})";
                case "Quaternion":
                    return "DataValueReader.ToQuaternion({0})";
            }

            if (type is IArrayTypeSymbol arrayType)
            {
                if (arrayType.ElementType.SpecialType == SpecialType.System_Int64)
                    return "DataValueReader.ToLongArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_Int32)
                    return "DataValueReader.ToIntArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_Single)
                    return "DataValueReader.ToFloatArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_String)
                    return "DataValueReader.ToStringArray({0})";
            }

            // AssetRef<T>: load the authored UUID from the TOML string into a typed
            // ref. AssetRef<T>.TryParse never throws and yields the empty ref for a
            // missing/blank/invalid value, so an absent or malformed UUID degrades to
            // AssetRef<T>.Empty rather than failing the whole populate pass. The
            // ternary returns the same `out var` on both arms (its value is the
            // populated-or-empty ref); the per-field `__ref{i}` name keeps the
            // temporary unique across the flattened populate delegate.
            if (type is INamedTypeSymbol named &&
                GeneratorTypes.IsExactEngineType(named.ConstructedFrom, "AssetRef") &&
                named.TypeArguments.Length == 1)
            {
                string assetRef = named.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string temp = "__ref" + fieldIndex.ToString(System.Globalization.CultureInfo.InvariantCulture);
                return "(" + assetRef + ".TryParse(Convert.ToString({0}), out var " + temp + ") ? " +
                    temp + " : " + temp + ")";
            }

            return null;
        }

        /// <summary>
        /// Field type tag JSON for the harvested data-asset schema, mirroring the
        /// <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> encoding the editor
        /// inspector already edits. Only the scalar/vector/array types
        /// <see cref="GetConversionExpression"/> supports reach here (nested-table and
        /// array-of-tables fields are tagged separately by <see cref="CollectFields"/>),
        /// so this never needs a fallback for an unsupported scalar; the array branch
        /// covers the four element types the runtime binary value reader loads. Returns
        /// <c>null</c> only for a shape that slipped past the conversion check, which the
        /// caller drops.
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
                    return null;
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
        public List<NestedTypeInfo> NestedTypes { get; }
        public string? ProjectSettingsName { get; }

        public DataAssetInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            string simpleName,
            ulong typeId,
            bool isAbstract,
            List<DataFieldInfo> fields,
            List<NestedTypeInfo> nestedTypes,
            string? projectSettingsName)
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            SimpleName = simpleName;
            TypeId = typeId;
            IsAbstract = isAbstract;
            Fields = fields;
            NestedTypes = nestedTypes;
            ProjectSettingsName = projectSettingsName;
        }
    }

    // How a data-asset field binds from its parsed TOML value.
    internal enum FieldKind
    {
        Scalar,     // scalar/vector/array via a conversion expression
        Table,      // [table] -> a nested plain-class field
        TableArray, // [[array-of-tables]] -> an array/List of nested plain-class elements
    }

    internal sealed class DataFieldInfo
    {
        public string Name { get; }
        public FieldKind Kind { get; }

        // Scalar: the conversion-expression format string ("{0}" = the boxed TOML value).
        public string ConversionExpression { get; }

        // Table / TableArray: the code-qualified nested element type.
        public string? NestedCode { get; }

        // TableArray: true for List<T>, false for T[].
        public bool IsList { get; }

        /// <summary>
        /// Field type tag JSON for the harvested manifest (the
        /// <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> encoding). Always
        /// non-null: a scalar field whose tag could not be computed is never constructed,
        /// and nested-table / array-of-tables fields carry a table (or array-of-table) tag.
        /// </summary>
        public string TypeTagJson { get; }

        /// <summary>
        /// The code-qualified declaring type to cast the target to when a more-derived field
        /// that is not bound hides this one; null when the name binds to this field.
        /// </summary>
        public string? OwnerCast { get; }

        private DataFieldInfo(
            string name, FieldKind kind, string conversionExpression, string? nestedCode, bool isList, string typeTagJson,
            string? ownerCast)
        {
            Name = name;
            Kind = kind;
            ConversionExpression = conversionExpression;
            NestedCode = nestedCode;
            IsList = isList;
            TypeTagJson = typeTagJson;
            OwnerCast = ownerCast;
        }

        public static DataFieldInfo Scalar(string name, string conversionExpression, string? typeTagJson, string? ownerCast) =>
            new DataFieldInfo(
                name, FieldKind.Scalar, conversionExpression, null, false,
                typeTagJson ?? FieldTypeJson.StringType, ownerCast);

        public static DataFieldInfo Table(string name, string nestedCode, string? ownerCast) =>
            new DataFieldInfo(name, FieldKind.Table, string.Empty, nestedCode, false, FieldTypeJson.TableType, ownerCast);

        public static DataFieldInfo TableArray(string name, string nestedCode, bool isList, string? ownerCast) =>
            new DataFieldInfo(
                name, FieldKind.TableArray, string.Empty, nestedCode, isList, FieldTypeJson.TableArrayType, ownerCast);
    }

    // A distinct nested plain-class type bound from a [table] / [[array-of-tables]] section.
    internal sealed class NestedTypeInfo
    {
        public string CodeQualifiedName { get; }
        public List<DataFieldInfo> Fields { get; }

        public NestedTypeInfo(string codeQualifiedName, List<DataFieldInfo> fields)
        {
            CodeQualifiedName = codeQualifiedName;
            Fields = fields;
        }
    }
}
