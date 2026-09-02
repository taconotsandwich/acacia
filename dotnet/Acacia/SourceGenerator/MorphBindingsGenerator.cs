using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public sealed class MorphBindingsGenerator : IIncrementalGenerator
    {
        private const string MorphBindingType = "acacia.animation3d.morphbinding";
        private const string BindingDomain = "Acacia.MorphBinding:v1\0";

        private static readonly DiagnosticDescriptor InvalidDescriptor = new DiagnosticDescriptor(
            "ACACIA401",
            "Invalid morph binding descriptor",
            "Morph binding in '{0}' is invalid: {1}",
            "Acacia.Morphs",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor DuplicateManagedType = new DiagnosticDescriptor(
            "ACACIA402",
            "Duplicate morph binding managed type",
            "Morph binding managed type '{0}' is declared by both '{1}' and '{2}'",
            "Acacia.Morphs",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<ParseResult> descriptors = context.AdditionalTextsProvider
                .Where(static file => file.Path.EndsWith(".acaciadata", StringComparison.OrdinalIgnoreCase))
                .Select(static (file, cancellationToken) =>
                    Parse(file.Path, file.GetText(cancellationToken)?.ToString()));

            IncrementalValueProvider<string> projectNamespace = context.AnalyzerConfigOptionsProvider
                .Select(static (options, _) => GeneratorNaming.ProjectNamespace(options));

            context.RegisterSourceOutput(
                descriptors.Collect().Combine(projectNamespace),
                static (production, input) => Emit(production, input.Left, input.Right));
        }

        private static ParseResult Parse(string path, string? text)
        {
            if (text == null)
            {
                return new ParseResult(path, null, null);
            }

            string? type = null;
            string? className = null;
            var targets = new List<Target>();
            string? targetName = null;
            bool inTarget = false;
            string? error = null;

            void FlushTarget()
            {
                if (!inTarget)
                {
                    return;
                }
                if (targetName == null)
                {
                    error ??= "every [[targets]] table requires a string 'name' field";
                }
                else
                {
                    targets.Add(new Target(targetName, GeneratorNaming.ManagedPropertyName(targetName)));
                }
                targetName = null;
                inTarget = false;
            }

            foreach (string line in text.Split('\n'))
            {
                string trimmed = line.Trim();
                if (trimmed == "[[targets]]")
                {
                    FlushTarget();
                    inTarget = true;
                    continue;
                }
                if (trimmed.StartsWith("[[", StringComparison.Ordinal))
                {
                    FlushTarget();
                    continue;
                }

                if (inTarget)
                {
                    if (GeneratorToml.TryReadStringAssignment(trimmed, "name", out string? name))
                    {
                        targetName = name;
                    }
                    continue;
                }

                if (GeneratorToml.TryReadStringAssignment(trimmed, "type", out string? parsedType))
                {
                    type = parsedType;
                }
                else if (GeneratorToml.TryReadStringAssignment(trimmed, "class_name", out string? parsedClassName))
                {
                    className = parsedClassName;
                }
            }

            FlushTarget();

            // Material descriptors share the .acaciadata extension, so anything that is
            // not a morph binding belongs to another generator and is left untouched.
            if (type != MorphBindingType)
            {
                return new ParseResult(path, null, null);
            }
            if (error != null)
            {
                return new ParseResult(path, null, error);
            }
            if (className == null)
            {
                return new ParseResult(path, null, "a string 'class_name' field is required");
            }
            if (!GeneratorNaming.IsIdentifier(className))
            {
                return new ParseResult(path, null, $"class_name '{className}' is not a valid C# identifier");
            }

            string? duplicateTarget = targets
                .GroupBy(target => target.ManagedName, StringComparer.Ordinal)
                .FirstOrDefault(group => group.Count() > 1)
                ?.Key;
            if (duplicateTarget != null)
            {
                return new ParseResult(
                    path,
                    null,
                    $"multiple morph targets generate the C# property name '{duplicateTarget}'");
            }

            Target? classNameClash = targets
                .FirstOrDefault(target => string.Equals(target.ManagedName, className, StringComparison.Ordinal));
            if (classNameClash != null)
            {
                return new ParseResult(
                    path,
                    null,
                    $"morph target '{classNameClash.Name}' generates the C# property name '{className}', "
                    + "which collides with the generated class name");
            }

            return new ParseResult(path, new Descriptor(path, className, targets.ToImmutableArray()), null);
        }

        private static void Emit(
            SourceProductionContext context,
            ImmutableArray<ParseResult> results,
            string projectNamespace)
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

                string fullName = projectNamespace + "." + result.Descriptor.ClassName;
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
                    item.Key.Replace('.', '_') + ".Morphs.g.cs",
                    SourceText.From(EmitDescriptor(item.Value, projectNamespace), Encoding.UTF8));
            }
        }

        private static string EmitDescriptor(Descriptor descriptor, string projectNamespace)
        {
            var source = new StringBuilder();
            source.AppendLine("// <auto-generated/>");
            source.AppendLine("using Acacia.Engine;");
            source.AppendLine("using Acacia.Engine.Animation3D;");
            source.AppendLine("using Acacia.Engine.Rendering3D;");
            source.AppendLine();
            source.Append("namespace ").Append(projectNamespace).AppendLine(";");
            source.AppendLine();
            source.Append("public sealed class ").Append(descriptor.ClassName).AppendLine(" : ImportedMorphBinding");
            source.AppendLine("{");
            source.Append("    private const ulong BindingSignature = ")
                .Append(BindingSignature(descriptor.Targets)).AppendLine("UL;");
            source.AppendLine();
            source.Append("    private ").Append(descriptor.ClassName)
                .AppendLine("(SkinnedMeshRenderer3D renderer) : base(renderer, BindingSignature)");
            source.AppendLine("    {");
            source.AppendLine("    }");
            source.AppendLine();
            source.Append("    public static ").Append(descriptor.ClassName)
                .AppendLine(" Bind(SkinnedMeshRenderer3D renderer) => new(renderer);");
            foreach (Target target in descriptor.Targets)
            {
                string literal = "\"" + Escape(target.Name) + "\"";
                source.AppendLine();
                source.Append("    public float ").Append(target.ManagedName).AppendLine();
                source.AppendLine("    {");
                source.Append("        get => Get(").Append(literal).AppendLine(");");
                source.Append("        set => Set(").Append(literal).AppendLine(", value);");
                source.AppendLine("    }");
            }
            source.AppendLine("}");
            return source.ToString();
        }

        /// <summary>
        /// Hashes the target set the importer baked so the runtime can reject a binding
        /// compiled against a morph asset that has since been re-imported. Targets are
        /// hashed in ordinal order, which keeps the signature independent of the order
        /// the descriptor happens to list them in.
        /// </summary>
        private static ulong BindingSignature(ImmutableArray<Target> targets)
        {
            var schema = new List<byte>(Encoding.UTF8.GetBytes(BindingDomain));
            foreach (string name in targets
                .Select(target => target.Name)
                .OrderBy(name => name, StringComparer.Ordinal))
            {
                schema.AddRange(Encoding.UTF8.GetBytes(name));
                schema.Add(0);
            }
            return XxHash64.Hash(schema.ToArray());
        }

        private static string Escape(string value)
        {
            var escaped = new StringBuilder(value.Length);
            foreach (char character in value)
            {
                if (character == '\\' || character == '"')
                {
                    escaped.Append('\\').Append(character);
                }
                else if (character < ' ' || character == '\u007f')
                {
                    escaped.Append("\\u").Append(((int)character).ToString("x4"));
                }
                else
                {
                    escaped.Append(character);
                }
            }
            return escaped.ToString();
        }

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
            internal Descriptor(string path, string className, ImmutableArray<Target> targets)
            {
                Path = path;
                ClassName = className;
                Targets = targets;
            }

            internal string Path { get; }
            internal string ClassName { get; }
            internal ImmutableArray<Target> Targets { get; }
        }

        private sealed class Target
        {
            internal Target(string name, string managedName)
            {
                Name = name;
                ManagedName = managedName;
            }

            internal string Name { get; }
            internal string ManagedName { get; }
        }
    }
}
