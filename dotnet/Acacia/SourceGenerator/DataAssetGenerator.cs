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

        // Manifest type tag for a nested [table] field: the editor inspector renders
        // it as a nested object whose own fields are described by the nested type's
        // populate helper. The element of an array-of-tables uses the same tag.
        // Internal (not private) because DataFieldInfo's factory methods reference it.
        internal const string TableTypeTagJson = "{\"kind\":\"table\"}";

        // Manifest type tag for an array/List of nested tables ([[array-of-tables]]).
        internal const string TableArrayTypeTagJson = "{\"kind\":\"array\",\"element\":{\"kind\":\"table\"}}";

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

            if (!InheritsFromAcaciaData(symbol))
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);

            byte[] nameBytes = Encoding.UTF8.GetBytes(fullyQualifiedName);
            ulong typeId = XxHash64.Hash(nameBytes);

            // Distinct nested plain-class types reachable from this asset's fields (transitively).
            // Keyed by code-qualified name so a type shared across fields emits one populate helper.
            Dictionary<string, NestedTypeInfo> nestedTypes = new Dictionary<string, NestedTypeInfo>();
            List<DataFieldInfo> fields = CollectFields(symbol, nestedTypes);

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
            INamedTypeSymbol owner, Dictionary<string, NestedTypeInfo> nestedTypes)
        {
            List<DataFieldInfo> fields = new List<DataFieldInfo>();
            int fieldIndex = 0;
            foreach (IFieldSymbol field in GetDataFields(owner))
            {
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
                    fields.Add(DataFieldInfo.Scalar(field.Name, conversion, GetFieldTypeTagJson(field.Type)));
                    continue;
                }

                // Check the collection (array / List<T>) shape first: a List<T> is itself a class
                // with a public parameterless ctor, so it would otherwise match AsNestedClass.
                INamedTypeSymbol? element = AsNestedClassElement(field.Type, out bool isList);
                if (element != null)
                {
                    RegisterNested(element, nestedTypes);
                    fields.Add(DataFieldInfo.TableArray(field.Name, NestedCode(element), isList));
                    continue;
                }

                INamedTypeSymbol? nested = AsNestedClass(field.Type);
                if (nested != null)
                {
                    RegisterNested(nested, nestedTypes);
                    fields.Add(DataFieldInfo.Table(field.Name, NestedCode(nested)));
                    continue;
                }

                // Unrecognized field type: skipped, matching the existing flat-field behavior, so
                // the manifest never promises a field the runtime cannot bind.
            }

            return fields;
        }

        private static void RegisterNested(
            INamedTypeSymbol nested, Dictionary<string, NestedTypeInfo> nestedTypes)
        {
            string code = NestedCode(nested);
            if (nestedTypes.ContainsKey(code))
                return;

            // Reserve the slot before recursing so a self/mutually referential nested type
            // (rare, but possible) does not loop forever.
            nestedTypes[code] = new NestedTypeInfo(code, Mangle(code), new List<DataFieldInfo>());
            List<DataFieldInfo> nestedFields = CollectFields(nested, nestedTypes);
            nestedTypes[code] = new NestedTypeInfo(code, Mangle(code), nestedFields);
        }

        private static string NestedCode(INamedTypeSymbol type) =>
            type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);

        private static string Mangle(string codeQualifiedName)
        {
            StringBuilder sb = new StringBuilder(codeQualifiedName.Length);
            foreach (char c in codeQualifiedName)
                sb.Append(char.IsLetterOrDigit(c) ? c : '_');
            return sb.ToString();
        }

        // A bindable nested-table field type: a concrete (non-abstract) class with a public
        // parameterless constructor, excluding string and the engine value types handled above.
        // Records/POCOs authored alongside the data asset qualify; structs and abstract types do not.
        private static INamedTypeSymbol? AsNestedClass(ITypeSymbol type)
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
            if (!HasPublicParameterlessConstructor(named))
                return null;
            return named;
        }

        // The element type of an array/List<T> field whose elements are bindable nested classes,
        // or null when the field is not such a collection.
        private static INamedTypeSymbol? AsNestedClassElement(ITypeSymbol type, out bool isList)
        {
            isList = false;

            if (type is IArrayTypeSymbol array)
                return AsNestedClass(array.ElementType);

            if (type is INamedTypeSymbol named &&
                named.IsGenericType &&
                named.ConstructedFrom.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    == "global::System.Collections.Generic.List<T>" &&
                named.TypeArguments.Length == 1)
            {
                isList = true;
                return AsNestedClass(named.TypeArguments[0]);
            }

            return null;
        }

        private static bool HasPublicParameterlessConstructor(INamedTypeSymbol type)
        {
            foreach (IMethodSymbol ctor in type.InstanceConstructors)
            {
                if (ctor.DeclaredAccessibility == Accessibility.Public && ctor.Parameters.Length == 0)
                    return true;
            }
            return false;
        }

        private static string? GetConversionExpression(ITypeSymbol type, int fieldIndex)
        {
            if (type.TypeKind == TypeKind.Enum)
            {
                string enumName = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                return "global::System.Enum.Parse<" + enumName +
                    ">(global::System.Convert.ToString({0}, " +
                    "global::System.Globalization.CultureInfo.InvariantCulture) ?? \"\")";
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
                IsExactEngineType(named.ConstructedFrom, "AssetRef") &&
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
                return "{\"kind\":\"enum\",\"variants\":" + JsonStringArray(variants) + "}";
            }

            switch (type.SpecialType)
            {
                case SpecialType.System_Int32:
                    return "{\"kind\":\"i32\"}";
                case SpecialType.System_Single:
                    return "{\"kind\":\"f32\"}";
                case SpecialType.System_Double:
                    return "{\"kind\":\"f64\"}";
                case SpecialType.System_Boolean:
                    return "{\"kind\":\"bool\"}";
                case SpecialType.System_Int64:
                    return "{\"kind\":\"i64\"}";
                case SpecialType.System_Byte:
                    return "{\"kind\":\"u32\"}";
                case SpecialType.System_String:
                    return "{\"kind\":\"string\"}";
            }

            switch (type.Name)
            {
                case "Vector2":
                    return "{\"kind\":\"vec2\"}";
                case "Vector3":
                    return "{\"kind\":\"vec3\"}";
                case "Vector4":
                    return "{\"kind\":\"vec4\"}";
                case "Quaternion":
                    return "{\"kind\":\"quat\"}";
            }

            if (type is IArrayTypeSymbol arrayType)
            {
                string? element = ElementTypeTagJson(arrayType.ElementType);
                if (element != null)
                {
                    return "{\"kind\":\"array\",\"element\":" + element + "}";
                }
            }

            // AssetRef<T> harvests as the typed `assetRef` variant of
            // acacia_api_desc::FieldType. The asset_type DescriptorRef carries the
            // target asset's canonical catalog key and the matching UUIDv5 id, so
            // the editor's reference picker can kind-filter against T without
            // wrapper-name aliases. Both id and key are required by the Rust
            // DescriptorRef deserializer. NOTE the snake_case `asset_type` key:
            // serde's `rename_all = "camelCase"` on the FieldType enum renames
            // the VARIANT tags only, not struct-variant fields, and a camelCase key
            // would be silently ignored (the Option field defaults to None, losing
            // the picker filter).
            if (type is INamedTypeSymbol named &&
                IsExactEngineType(named.ConstructedFrom, "AssetRef") &&
                named.TypeArguments.Length == 1)
            {
                if (named.TypeArguments[0] is not INamedTypeSymbol assetType)
                    return null;
                string key = AssetReferenceKey(assetType);
                string id = ComputeDescriptorUuid(key);
                return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                    JsonString(id) + ",\"key\":" + JsonString(key) + "}}";
            }

            return null;
        }

        private static string AssetReferenceKey(INamedTypeSymbol assetType)
        {
            foreach (AttributeData attr in assetType.GetAttributes())
            {
                if (!IsExactEngineType(attr.AttributeClass, "AssetCatalogTypeAttribute"))
                {
                    continue;
                }
                if (attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is string key)
                {
                    return key;
                }
            }

            return assetType.Name;
        }

        /// <summary>
        /// UUIDv5 for a descriptor key, matching Rust
        /// <c>acacia_api_desc::DescriptorKey::descriptor_id</c>:
        /// <c>Uuid::new_v5(NAMESPACE_URL, "acacia://descriptor/{key}")</c>. Computed
        /// here (rather than at runtime) so the harvested manifest carries the same
        /// stable id the Rust editor expects, guaranteeing the cross-language
        /// DescriptorRef round-trips. SHA1 over the 16-byte big-endian URL-namespace
        /// UUID followed by the UTF-8 name; first 16 bytes become the id with the v5
        /// version and RFC 4122 variant bits stamped in.
        /// </summary>
        private static string ComputeDescriptorUuid(string key)
        {
            // RFC 4122 URL namespace UUID 6ba7b811-9dad-11d1-80b4-00c04fd430c8,
            // serialized big-endian (network byte order).
            byte[] namespaceBytes =
            {
                0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
                0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
            };

            byte[] nameBytes = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
            byte[] input = new byte[namespaceBytes.Length + nameBytes.Length];
            System.Buffer.BlockCopy(namespaceBytes, 0, input, 0, namespaceBytes.Length);
            System.Buffer.BlockCopy(nameBytes, 0, input, namespaceBytes.Length, nameBytes.Length);

            byte[] hash;
            using (System.Security.Cryptography.SHA1 sha1 = System.Security.Cryptography.SHA1.Create())
            {
                hash = sha1.ComputeHash(input);
            }

            byte[] uuid = new byte[16];
            System.Array.Copy(hash, uuid, 16);
            uuid[6] = (byte)((uuid[6] & 0x0F) | 0x50); // version 5
            uuid[8] = (byte)((uuid[8] & 0x3F) | 0x80); // RFC 4122 variant

            StringBuilder sb = new StringBuilder(36);
            for (int i = 0; i < 16; i++)
            {
                if (i == 4 || i == 6 || i == 8 || i == 10)
                    sb.Append('-');
                sb.Append(uuid[i].ToString("x2", System.Globalization.CultureInfo.InvariantCulture));
            }
            return sb.ToString();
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

        private DataFieldInfo(
            string name, FieldKind kind, string conversionExpression, string? nestedCode, bool isList, string typeTagJson)
        {
            Name = name;
            Kind = kind;
            ConversionExpression = conversionExpression;
            NestedCode = nestedCode;
            IsList = isList;
            TypeTagJson = typeTagJson;
        }

        public static DataFieldInfo Scalar(string name, string conversionExpression, string? typeTagJson) =>
            new DataFieldInfo(
                name, FieldKind.Scalar, conversionExpression, null, false,
                typeTagJson ?? "{\"kind\":\"string\"}");

        public static DataFieldInfo Table(string name, string nestedCode) =>
            new DataFieldInfo(name, FieldKind.Table, string.Empty, nestedCode, false, DataAssetGenerator.TableTypeTagJson);

        public static DataFieldInfo TableArray(string name, string nestedCode, bool isList) =>
            new DataFieldInfo(name, FieldKind.TableArray, string.Empty, nestedCode, isList, DataAssetGenerator.TableArrayTypeTagJson);
    }

    // A distinct nested plain-class type bound from a [table] / [[array-of-tables]] section.
    internal sealed class NestedTypeInfo
    {
        public string CodeQualifiedName { get; }
        public string Mangled { get; }
        public List<DataFieldInfo> Fields { get; }

        public NestedTypeInfo(string codeQualifiedName, string mangled, List<DataFieldInfo> fields)
        {
            CodeQualifiedName = codeQualifiedName;
            Mangled = mangled;
            Fields = fields;
        }
    }
}
