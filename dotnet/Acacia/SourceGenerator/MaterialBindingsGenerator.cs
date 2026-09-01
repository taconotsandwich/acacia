using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public sealed class MaterialBindingsGenerator : IIncrementalGenerator
    {
        private const string MaterialShaderType = "acacia.material.materialshader";
        private const string BindingDomain = "Acacia.ProjectMaterial:v1\0";

        private static readonly DiagnosticDescriptor InvalidDescriptor = new DiagnosticDescriptor(
            "ACACIA301",
            "Invalid project material binding descriptor",
            "Project material binding in '{0}' is invalid: {1}",
            "Acacia.Materials",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor DuplicateManagedType = new DiagnosticDescriptor(
            "ACACIA302",
            "Duplicate project material managed type",
            "Project material managed type '{0}' is declared by both '{1}' and '{2}'",
            "Acacia.Materials",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<ParseResult> descriptors = context.AdditionalTextsProvider
                .Where(static file => file.Path.EndsWith(".acaciadata", StringComparison.OrdinalIgnoreCase))
                .Select(static (file, cancellationToken) =>
                    Parse(file.Path, file.GetText(cancellationToken)?.ToString()));

            context.RegisterSourceOutput(descriptors.Collect(), static (production, results) =>
                Emit(production, results));
        }

        private static ParseResult Parse(string path, string? text)
        {
            if (text == null)
            {
                return new ParseResult(path, null, null);
            }

            string? type = null;
            string? managedType = null;
            var properties = new List<Property>();
            string? propertyName = null;
            string? propertyKind = null;
            bool inProperty = false;

            string? FlushProperty()
            {
                if (!inProperty)
                {
                    return null;
                }
                if (propertyName == null || propertyKind == null)
                {
                    return "every [[properties]] table requires string 'name' and 'kind' fields";
                }
                if (!TryManagedType(propertyKind, out string? managedPropertyType, out string? getter, out string? setter))
                {
                    return $"property '{propertyName}' has unsupported kind '{propertyKind}'";
                }
                properties.Add(new Property(
                    propertyName,
                    propertyKind,
                    ManagedPropertyName(propertyName),
                    managedPropertyType!,
                    getter!,
                    setter!));
                propertyName = null;
                propertyKind = null;
                inProperty = false;
                return null;
            }

            foreach (string line in text.Split('\n'))
            {
                string trimmed = line.Trim();
                if (trimmed == "[[properties]]")
                {
                    string? error = FlushProperty();
                    if (error != null)
                    {
                        return new ParseResult(path, null, error);
                    }
                    inProperty = true;
                    continue;
                }
                if (trimmed.StartsWith("[[", StringComparison.Ordinal))
                {
                    string? error = FlushProperty();
                    if (error != null)
                    {
                        return new ParseResult(path, null, error);
                    }
                    continue;
                }

                if (inProperty)
                {
                    if (GeneratorToml.TryReadStringAssignment(trimmed, "name", out string? name))
                    {
                        propertyName = name;
                    }
                    else if (GeneratorToml.TryReadStringAssignment(trimmed, "kind", out string? kind))
                    {
                        propertyKind = kind;
                    }
                    continue;
                }

                if (GeneratorToml.TryReadStringAssignment(trimmed, "type", out string? parsedType))
                {
                    type = parsedType;
                }
                else if (GeneratorToml.TryReadStringAssignment(trimmed, "managed_type", out string? parsedManagedType))
                {
                    managedType = parsedManagedType;
                }
            }

            string? flushError = FlushProperty();
            if (flushError != null)
            {
                return new ParseResult(path, null, flushError);
            }
            if (type != MaterialShaderType || managedType == null)
            {
                return new ParseResult(path, null, null);
            }
            if (!TrySplitManagedType(managedType, out string? managedNamespace, out string? className))
            {
                return new ParseResult(path, null, $"managed_type '{managedType}' must be a fully qualified C# type name");
            }

            string? duplicateProperty = properties
                .GroupBy(property => property.ManagedName, StringComparer.Ordinal)
                .FirstOrDefault(group => group.Count() > 1)
                ?.Key;
            if (duplicateProperty != null)
            {
                return new ParseResult(
                    path,
                    null,
                    $"multiple shader properties generate the C# property name '{duplicateProperty}'");
            }

            var propertyHashes = new HashSet<ulong>();
            foreach (Property property in properties)
            {
                if (!propertyHashes.Add(PropertyKey(property.Name)))
                {
                    return new ParseResult(path, null, "two shader property names have the same stable binding key");
                }
            }

            return new ParseResult(
                path,
                new Descriptor(path, managedNamespace!, className!, properties.ToImmutableArray()),
                null);
        }

        private static void Emit(SourceProductionContext context, ImmutableArray<ParseResult> results)
        {
            var descriptors = new Dictionary<string, Descriptor>(StringComparer.Ordinal);
            foreach (ParseResult result in results)
            {
                if (result.Error != null)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        InvalidDescriptor,
                        Location.None,
                        result.Path,
                        result.Error));
                    continue;
                }
                if (result.Descriptor == null)
                {
                    continue;
                }

                string fullName = result.Descriptor.Namespace + "." + result.Descriptor.ClassName;
                if (descriptors.TryGetValue(fullName, out Descriptor? previous))
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DuplicateManagedType,
                        Location.None,
                        fullName,
                        previous.Path,
                        result.Path));
                    continue;
                }
                descriptors.Add(fullName, result.Descriptor);
            }

            foreach (KeyValuePair<string, Descriptor> item in descriptors.OrderBy(item => item.Key, StringComparer.Ordinal))
            {
                context.AddSource(
                    item.Key.Replace('.', '_') + ".Material.g.cs",
                    SourceText.From(EmitDescriptor(item.Value), Encoding.UTF8));
            }
        }

        private static string EmitDescriptor(Descriptor descriptor)
        {
            ulong bindingSignature = BindingSignature(descriptor.Properties);
            var source = new StringBuilder();
            source.AppendLine("// <auto-generated/>");
            source.AppendLine("using System.Numerics;");
            source.AppendLine("using Acacia.Engine;");
            source.AppendLine("using Acacia.Engine.Mathematics;");
            source.AppendLine("using Acacia.Engine.Rendering;");
            source.AppendLine();
            source.Append("namespace ").Append(descriptor.Namespace).AppendLine(";");
            source.AppendLine();
            source.Append("public sealed class ").Append(descriptor.ClassName).AppendLine(" : ProjectMaterial");
            source.AppendLine("{");
            source.Append("    private const ulong BindingSignature = ")
                .Append(bindingSignature).AppendLine("UL;");
            foreach (Property property in descriptor.Properties)
            {
                source.Append("    private const ulong ").Append(property.ManagedName)
                    .Append("Key = ").Append(PropertyKey(property.Name)).AppendLine("UL;");
            }
            source.AppendLine();
            source.Append("    public ").Append(descriptor.ClassName)
                .AppendLine("(AssetRef<MaterialAsset> asset) : base(asset, BindingSignature)");
            source.AppendLine("    {");
            source.AppendLine("    }");
            foreach (Property property in descriptor.Properties)
            {
                source.AppendLine();
                source.Append("    public ").Append(property.ManagedType).Append(' ')
                    .Append(property.ManagedName).AppendLine();
                source.AppendLine("    {");
                source.Append("        get => ").Append(property.Getter).Append('(')
                    .Append(property.ManagedName).AppendLine("Key);");
                source.Append("        set => ").Append(property.Setter).Append('(')
                    .Append(property.ManagedName).AppendLine("Key, value);");
                source.AppendLine("    }");
            }
            source.AppendLine("}");
            return source.ToString();
        }

        private static ulong BindingSignature(ImmutableArray<Property> properties)
        {
            var schema = new List<byte>(Encoding.UTF8.GetBytes(BindingDomain));
            foreach (Property property in properties)
            {
                schema.AddRange(Encoding.UTF8.GetBytes(property.Kind));
                schema.Add((byte)':');
                schema.AddRange(Encoding.UTF8.GetBytes(property.Name));
                schema.Add(0);
            }
            return XxHash64.Hash(schema.ToArray());
        }

        private static ulong PropertyKey(string name) =>
            XxHash64.Hash(Encoding.UTF8.GetBytes(name));

        private static bool TryManagedType(
            string kind,
            out string? managedType,
            out string? getter,
            out string? setter)
        {
            (managedType, getter, setter) = kind switch
            {
                "float" => ("float", "GetFloat", "SetFloat"),
                "vec2" => ("Vector2", "GetVector2", "SetVector2"),
                "vec3" => ("Vector3", "GetVector3", "SetVector3"),
                "vec4" => ("Vector4", "GetVector4", "SetVector4"),
                "color" => ("Color", "GetColor", "SetColor"),
                "sint" => ("int", "GetInt", "SetInt"),
                "uint" => ("uint", "GetUInt", "SetUInt"),
                "bool" => ("bool", "GetBool", "SetBool"),
                "texture2d" => ("AssetRef<TextureAsset>", "GetTexture", "SetTexture"),
                _ => (null, null, null),
            };
            return managedType != null;
        }

        private static bool TrySplitManagedType(
            string fullName,
            out string? managedNamespace,
            out string? className)
        {
            int separator = fullName.LastIndexOf('.');
            managedNamespace = separator > 0 ? fullName.Substring(0, separator) : null;
            className = separator > 0 ? fullName.Substring(separator + 1) : null;
            if (managedNamespace == null || className == null || !IsIdentifier(className))
            {
                return false;
            }
            return managedNamespace.Split('.').All(IsIdentifier);
        }

        private static string ManagedPropertyName(string name)
        {
            var result = new StringBuilder();
            bool uppercase = true;
            foreach (char character in name)
            {
                if (!char.IsLetterOrDigit(character))
                {
                    uppercase = true;
                    continue;
                }
                result.Append(uppercase ? char.ToUpperInvariant(character) : character);
                uppercase = false;
            }
            if (result.Length == 0 || char.IsDigit(result[0]))
            {
                result.Insert(0, '_');
            }
            return result.ToString();
        }

        private static bool IsIdentifier(string value) =>
            value.Length > 0
            && (char.IsLetter(value[0]) || value[0] == '_')
            && value.Skip(1).All(character => char.IsLetterOrDigit(character) || character == '_')
            && SyntaxFacts.GetKeywordKind(value) == SyntaxKind.None
            && SyntaxFacts.GetContextualKeywordKind(value) == SyntaxKind.None;

        private sealed class ParseResult
        {
            internal ParseResult(string path, Descriptor? descriptor, string? error)
            {
                Path = path;
                Descriptor = descriptor;
                Error = error;
            }

            internal string Path { get; }
            internal Descriptor? Descriptor { get; }
            internal string? Error { get; }
        }

        private sealed class Descriptor
        {
            internal Descriptor(
                string path,
                string managedNamespace,
                string className,
                ImmutableArray<Property> properties)
            {
                Path = path;
                Namespace = managedNamespace;
                ClassName = className;
                Properties = properties;
            }

            internal string Path { get; }
            internal string Namespace { get; }
            internal string ClassName { get; }
            internal ImmutableArray<Property> Properties { get; }
        }

        private sealed class Property
        {
            internal Property(
                string name,
                string kind,
                string managedName,
                string managedType,
                string getter,
                string setter)
            {
                Name = name;
                Kind = kind;
                ManagedName = managedName;
                ManagedType = managedType;
                Getter = getter;
                Setter = setter;
            }

            internal string Name { get; }
            internal string Kind { get; }
            internal string ManagedName { get; }
            internal string ManagedType { get; }
            internal string Getter { get; }
            internal string Setter { get; }
        }
    }
}
