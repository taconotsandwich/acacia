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

            List<DataFieldInfo> fields = new List<DataFieldInfo>();
            foreach (IFieldSymbol field in GetDataFields(symbol))
            {
                string? conversion = GetConversionExpression(field.Type);
                if (conversion != null)
                {
                    fields.Add(new DataFieldInfo(field.Name, conversion));
                }
            }

            return new DataAssetInfo(
                fullyQualifiedName,
                codeQualifiedName,
                symbol.Name,
                typeId,
                symbol.IsAbstract,
                fields,
                GetProjectSettingsName(symbol));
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
                    string valueVar = $"__v{valueIndex}";
                    string conversion = string.Format(f.ConversionExpression, valueVar);
                    sb.AppendLine($"                    if (fields.TryGetValue(\"{f.Name}\", out var {valueVar})) {instanceVar}.{f.Name} = {conversion};");
                    valueIndex++;
                }
                sb.AppendLine("                });");
                if (d.ProjectSettingsName != null)
                {
                    sb.AppendLine($"            ProjectSettings.RegisterGenerated<{d.CodeQualifiedName}>(\"{EscapeString(d.ProjectSettingsName)}\");");
                }
                typeIndex++;
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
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

    internal sealed class DataFieldInfo
    {
        public string Name { get; }
        public string ConversionExpression { get; }

        public DataFieldInfo(string name, string conversionExpression)
        {
            Name = name;
            ConversionExpression = conversionExpression;
        }
    }
}
