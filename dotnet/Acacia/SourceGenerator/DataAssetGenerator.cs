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
    public class DataAssetGenerator : IIncrementalGenerator
    {
        private const string DataBaseName = "AcaciaData";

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
        // <paramref name="nestedTypes"/>.
        private static List<DataFieldInfo> CollectFields(
            INamedTypeSymbol owner, Dictionary<string, NestedTypeInfo> nestedTypes)
        {
            List<DataFieldInfo> fields = new List<DataFieldInfo>();
            foreach (IFieldSymbol field in GetDataFields(owner))
            {
                string? conversion = GetConversionExpression(field.Type);
                if (conversion != null)
                {
                    fields.Add(DataFieldInfo.Scalar(field.Name, conversion));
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

                // Unrecognized field type: skipped, matching the existing flat-field behavior.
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

        private static string? GetConversionExpression(ITypeSymbol type)
        {
            if (type.TypeKind == TypeKind.Enum)
            {
                string enumName = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                return "(" + enumName + ")Convert.ToInt32({0})";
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
                    return "TomlReader.ToVector2({0})";
                case "Vector3":
                    return "TomlReader.ToVector3({0})";
                case "Vector4":
                    return "TomlReader.ToVector4({0})";
                case "Quaternion":
                    return "TomlReader.ToQuaternion({0})";
            }

            if (type is IArrayTypeSymbol arrayType)
            {
                if (arrayType.ElementType.SpecialType == SpecialType.System_Int64)
                    return "TomlReader.ToLongArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_Int32)
                    return "TomlReader.ToIntArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_Single)
                    return "TomlReader.ToFloatArray({0})";
                if (arrayType.ElementType.SpecialType == SpecialType.System_String)
                    return "TomlReader.ToStringArray({0})";
            }

            return null;
        }

        private static IEnumerable<IFieldSymbol> GetDataFields(INamedTypeSymbol symbol)
        {
            HashSet<string> seen = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != DataBaseName)
            {
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                    {
                        continue;
                    }

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool isInternal = field.DeclaredAccessibility == Accessibility.Internal;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");

                    if (!field.IsStatic &&
                        !field.IsConst &&
                        !field.IsReadOnly &&
                        (isPublic || (isInternal && hasSerializeField)) &&
                        seen.Add(field.Name))
                    {
                        yield return field;
                    }
                }
                current = current.BaseType;
            }
        }

        private static bool HasAttribute(ISymbol symbol, params string[] names)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (attrName == null)
                {
                    continue;
                }

                foreach (string name in names)
                {
                    if (attrName == name)
                    {
                        return true;
                    }
                }
            }

            return false;
        }

        private static bool InheritsFromAcaciaData(INamedTypeSymbol symbol)
        {
            INamedTypeSymbol? current = symbol.BaseType;
            while (current != null)
            {
                if (current.Name == DataBaseName)
                {
                    return true;
                }
                current = current.BaseType;
            }
            return false;
        }

        private static string? GetProjectSettingsName(INamedTypeSymbol symbol)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (attrName != "ProjectSettingsAttribute" && attrName != "ProjectSettings")
                    continue;

                if (attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is string name)
                {
                    return name;
                }
            }

            return null;
        }

        private static string EscapeString(string value)
        {
            return value.Replace("\\", "\\\\").Replace("\"", "\\\"");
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
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class DataRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void RegisterManagedDataTypes()");
            sb.AppendLine("        {");
            sb.AppendLine("            RegisterManagedTypes();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");
            sb.AppendLine("            RegisterManagedTypes();");
            foreach (DataAssetInfo d in dataAssets)
            {
                if (d.IsAbstract)
                    continue;
                sb.AppendLine($"            ScriptRuntime.RegisterDataType(0x{d.TypeId:X16}UL, \"{d.FullyQualifiedName}\");");
            }
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        private static void RegisterManagedTypes()");
            sb.AppendLine("        {");
            int typeIndex = 0;
            int valueIndex = 0;
            foreach (DataAssetInfo d in dataAssets)
            {
                sb.AppendLine($"            Assets.RegisterDataAssetType<{d.CodeQualifiedName}>(\"{EscapeString(d.SimpleName)}\");");
                if (d.IsAbstract)
                {
                    typeIndex++;
                    continue;
                }

                string instanceVar = $"__data{typeIndex}";
                sb.AppendLine("            DataBridge.RegisterDataType(");
                sb.AppendLine($"                0x{d.TypeId:X16}UL,");
                sb.AppendLine($"                \"{EscapeString(d.SimpleName)}\",");
                sb.AppendLine($"                static () => new {d.CodeQualifiedName}(),");
                sb.AppendLine("                static (instance, fields) =>");
                sb.AppendLine("                {");
                sb.AppendLine($"                    var {instanceVar} = ({d.CodeQualifiedName})instance;");
                foreach (DataFieldInfo f in d.Fields)
                {
                    AppendFieldBinding(sb, "                    ", instanceVar, f, ref valueIndex);
                }
                sb.AppendLine("                });");
                if (d.ProjectSettingsName != null)
                {
                    sb.AppendLine($"            ProjectSettings.RegisterGenerated<{d.CodeQualifiedName}>(\"{EscapeString(d.ProjectSettingsName)}\");");
                }
                typeIndex++;
            }
            sb.AppendLine("        }");

            // Emit one populate helper per distinct nested plain-class type reachable from any
            // data asset (deduped across assets by code-qualified name).
            Dictionary<string, NestedTypeInfo> nested = new Dictionary<string, NestedTypeInfo>();
            foreach (DataAssetInfo d in dataAssets)
            {
                foreach (NestedTypeInfo n in d.NestedTypes)
                {
                    if (!nested.ContainsKey(n.CodeQualifiedName))
                        nested[n.CodeQualifiedName] = n;
                }
            }

            foreach (NestedTypeInfo n in nested.Values)
            {
                sb.AppendLine();
                AppendNestedHelper(sb, n, ref valueIndex);
            }

            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        // Emit the binding for one field of <paramref name="targetVar"/> from a `fields` dictionary
        // in scope: a scalar/array conversion, a nested-table populate, or an array-of-tables loop.
        private static void AppendFieldBinding(
            StringBuilder sb, string indent, string targetVar, DataFieldInfo f, ref int valueIndex)
        {
            string valueVar = $"__v{valueIndex++}";
            switch (f.Kind)
            {
                case FieldKind.Scalar:
                    string conversion = string.Format(f.ConversionExpression, valueVar);
                    sb.AppendLine($"{indent}if (fields.TryGetValue(\"{f.Name}\", out var {valueVar})) {targetVar}.{f.Name} = {conversion};");
                    break;

                case FieldKind.Table:
                    sb.AppendLine($"{indent}if (fields.TryGetValue(\"{f.Name}\", out var {valueVar})) {targetVar}.{f.Name} = {PopulateName(f.NestedCode!)}(TomlReader.ToTable({valueVar}, \"{f.Name}\"));");
                    break;

                case FieldKind.TableArray:
                    string listVar = $"__l{valueIndex++}";
                    string idxVar = $"__i{valueIndex++}";
                    string assign = f.IsList
                        ? $"new System.Collections.Generic.List<{f.NestedCode}>({listVar}.Count)"
                        : $"new {f.NestedCode}[{listVar}.Count]";
                    sb.AppendLine($"{indent}if (fields.TryGetValue(\"{f.Name}\", out var {valueVar}))");
                    sb.AppendLine($"{indent}{{");
                    sb.AppendLine($"{indent}    var {listVar} = TomlReader.ToTableArray({valueVar}, \"{f.Name}\");");
                    sb.AppendLine($"{indent}    var {f.Name}__dst = {assign};");
                    sb.AppendLine($"{indent}    for (int {idxVar} = 0; {idxVar} < {listVar}.Count; {idxVar}++)");
                    if (f.IsList)
                        sb.AppendLine($"{indent}        {f.Name}__dst.Add({PopulateName(f.NestedCode!)}({listVar}[{idxVar}]));");
                    else
                        sb.AppendLine($"{indent}        {f.Name}__dst[{idxVar}] = {PopulateName(f.NestedCode!)}({listVar}[{idxVar}]);");
                    sb.AppendLine($"{indent}    {targetVar}.{f.Name} = {f.Name}__dst;");
                    sb.AppendLine($"{indent}}}");
                    break;
            }
        }

        // Emit `private static T __PopulateNested_<mangle>(Dictionary<string,object> fields)` that
        // constructs a T, rejects unknown keys loudly, binds each field, and returns it.
        private static void AppendNestedHelper(StringBuilder sb, NestedTypeInfo n, ref int valueIndex)
        {
            sb.AppendLine($"        private static {n.CodeQualifiedName} {PopulateName(n.CodeQualifiedName)}(System.Collections.Generic.Dictionary<string, object> fields)");
            sb.AppendLine("        {");
            sb.AppendLine($"            var __t = new {n.CodeQualifiedName}();");

            StringBuilder known = new StringBuilder();
            foreach (DataFieldInfo f in n.Fields)
                known.Append($", \"{f.Name}\"");
            sb.AppendLine($"            TomlReader.RequireKnownTableKeys(fields, \"{EscapeString(n.CodeQualifiedName)}\"{known});");

            foreach (DataFieldInfo f in n.Fields)
            {
                AppendFieldBinding(sb, "            ", "__t", f, ref valueIndex);
            }

            sb.AppendLine("            return __t;");
            sb.AppendLine("        }");
        }

        private static string PopulateName(string codeQualifiedName) =>
            "__PopulateNested_" + Mangle(codeQualifiedName);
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

        private DataFieldInfo(string name, FieldKind kind, string conversionExpression, string? nestedCode, bool isList)
        {
            Name = name;
            Kind = kind;
            ConversionExpression = conversionExpression;
            NestedCode = nestedCode;
            IsList = isList;
        }

        public static DataFieldInfo Scalar(string name, string conversionExpression) =>
            new DataFieldInfo(name, FieldKind.Scalar, conversionExpression, null, false);

        public static DataFieldInfo Table(string name, string nestedCode) =>
            new DataFieldInfo(name, FieldKind.Table, string.Empty, nestedCode, false);

        public static DataFieldInfo TableArray(string name, string nestedCode, bool isList) =>
            new DataFieldInfo(name, FieldKind.TableArray, string.Empty, nestedCode, isList);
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
