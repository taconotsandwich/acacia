using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public sealed partial class TestRegistrationGenerator : IIncrementalGenerator
    {
        private const string AttributePrefix = "Acacia.Testing.";
        private static readonly DiagnosticDescriptor InvalidTest = new DiagnosticDescriptor(
            "ACACIA601",
            "Invalid project test declaration",
            "{0}",
            "Acacia.Testing",
            DiagnosticSeverity.Error,
            true
        );

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            var methods = context
                .SyntaxProvider.ForAttributeWithMetadataName(
                    AttributePrefix + "AcaciaTestAttribute",
                    static (node, _) => node is MethodDeclarationSyntax,
                    static (attributeContext, _) => (IMethodSymbol)attributeContext.TargetSymbol
                )
                .Collect();
            var enabled = context.AnalyzerConfigOptionsProvider.Select(
                static (provider, _) =>
                {
                    provider.GlobalOptions.TryGetValue("build_property.AcaciaTestAssembly", out string? value);
                    provider.GlobalOptions.TryGetValue("build_property.AcaciaTestEntryAssembly", out string? entry);
                    return (
                        Enabled: string.Equals(value, "true", StringComparison.OrdinalIgnoreCase),
                        Entry: string.Equals(entry, "true", StringComparison.OrdinalIgnoreCase)
                    );
                }
            );
            context.RegisterSourceOutput(
                methods.Combine(context.CompilationProvider).Combine(enabled),
                static (output, input) =>
                {
                    if (!input.Right.Enabled)
                        return;
                    Emit(output, input.Left.Left, input.Left.Right, input.Right.Entry);
                }
            );
        }

        private static void Emit(
            SourceProductionContext output,
            ImmutableArray<IMethodSymbol> methods,
            Compilation compilation,
            bool entry
        )
        {
            string assembly = compilation.AssemblyName ?? "Tests";
            string module =
                "Acacia.Generated.Tests.Module_"
                + XxHash64.Hash(Encoding.UTF8.GetBytes(assembly)).ToString("x16", CultureInfo.InvariantCulture);
            var cases = new List<Case>();
            foreach (
                IMethodSymbol method in methods
                    .Distinct<IMethodSymbol>(SymbolEqualityComparer.Default)
                    .OrderBy(item => item.ToDisplayString(), StringComparer.Ordinal)
            )
            {
                string? error = ValidateMethod(method, allowParameters: true);
                INamedTypeSymbol type = method.ContainingType;
                IMethodSymbol[] before = Hooks(type, "BeforeEachAttribute");
                IMethodSymbol[] after = Hooks(type, "AfterEachAttribute").Reverse().ToArray();
                foreach (IMethodSymbol hook in before.Concat(after))
                    error ??= ValidateMethod(hook, allowParameters: false);
                bool needsInstance = !method.IsStatic || before.Concat(after).Any(hook => !hook.IsStatic);
                if (needsInstance && !GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                    error ??= $"Test class '{type}' requires an accessible parameterless constructor.";
                if (error is not null)
                {
                    Report(output, method, error);
                    continue;
                }

                AttributeData testAttribute = Attribute(method, "AcaciaTestAttribute")!;
                AttributeData[] rows = method
                    .GetAttributes()
                    .Where(item => item.AttributeClass?.ToDisplayString() == AttributePrefix + "TestCaseAttribute")
                    .ToArray();
                if (rows.Length == 0)
                    AddCase(
                        output,
                        cases,
                        compilation,
                        assembly,
                        method,
                        testAttribute,
                        before,
                        after,
                        ImmutableArray<TypedConstant>.Empty,
                        needsInstance,
                        false
                    );
                else
                    foreach (AttributeData row in rows)
                        AddCase(
                            output,
                            cases,
                            compilation,
                            assembly,
                            method,
                            testAttribute,
                            before,
                            after,
                            row.ConstructorArguments[0].Values,
                            needsInstance,
                            true
                        );
            }
            output.AddSource("AcaciaTestModule.g.cs", SourceText.From(EmitModule(module, cases), Encoding.UTF8));
            if (entry)
            {
                var modules = new SortedSet<string>(StringComparer.Ordinal) { "global::" + module };
                foreach (IAssemblySymbol referenced in compilation.SourceModule.ReferencedAssemblySymbols)
                foreach (AttributeData attribute in referenced.GetAttributes())
                    if (
                        attribute.AttributeClass?.ToDisplayString() == AttributePrefix + "TestModuleAttribute"
                        && attribute.ConstructorArguments[0].Value is INamedTypeSymbol moduleType
                    )
                        modules.Add(moduleType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat));
                output.AddSource("AcaciaTestBootstrap.g.cs", SourceText.From(EmitBootstrap(modules), Encoding.UTF8));
            }
        }

        private static string? ValidateMethod(IMethodSymbol method, bool allowParameters)
        {
            INamedTypeSymbol type = method.ContainingType;
            if (
                type.ContainingType is not null
                || type.IsGenericType
                || type.IsAbstract && !type.IsStatic
                || type.TypeKind != TypeKind.Class
                || !Accessible(type)
                || type.BaseType?.SpecialType != SpecialType.System_Object
            )
                return $"Test class '{type}' must be an accessible, top-level, non-generic class deriving directly "
                    + "from object.";
            if (!Accessible(method) || method.IsGenericMethod || method.IsAbstract)
                return $"Test method '{method}' must be public or internal, non-generic, and concrete.";
            if (method.IsAsync && method.ReturnsVoid)
                return $"Test method '{method}' must return Task instead of async void so failures can be observed.";
            if (!method.ReturnsVoid && method.ReturnType.ToDisplayString() != "System.Threading.Tasks.Task")
                return $"Test method '{method}' must return void or System.Threading.Tasks.Task.";
            if (method.Parameters.Any(parameter => parameter.RefKind != RefKind.None || parameter.IsParams))
                return $"Test method '{method}' cannot declare ref, out, in, or params parameters.";
            int contextCount = method.Parameters.Count(parameter => IsContext(parameter.Type));
            if (contextCount > 1 || contextCount == 1 && !IsContext(method.Parameters[0].Type))
                return $"TestContext must be the first parameter of '{method}'.";
            if (!allowParameters && method.Parameters.Length > contextCount)
                return $"Test hook '{method}' accepts only an optional TestContext parameter.";
            return null;
        }

        private static void AddCase(
            SourceProductionContext output,
            List<Case> cases,
            Compilation compilation,
            string assembly,
            IMethodSymbol method,
            AttributeData options,
            IMethodSymbol[] before,
            IMethodSymbol[] after,
            ImmutableArray<TypedConstant> arguments,
            bool needsInstance,
            bool parameterized
        )
        {
            int offset = method.Parameters.Length > 0 && IsContext(method.Parameters[0].Type) ? 1 : 0;
            if (arguments.Length != method.Parameters.Length - offset)
            {
                Report(
                    output,
                    method,
                    $"Test case for '{method}' supplies {arguments.Length} arguments; "
                        + $"{method.Parameters.Length - offset} are required."
                );
                return;
            }
            for (int index = 0; index < arguments.Length; index++)
            {
                TypedConstant argument = arguments[index];
                ITypeSymbol target = method.Parameters[index + offset].Type;
                if (
                    argument.Kind is TypedConstantKind.Error or TypedConstantKind.Array or TypedConstantKind.Type
                    || argument.IsNull && target.IsValueType
                    || !argument.IsNull
                        && (
                            argument.Type is null
                            || !((CSharpCompilation)compilation).ClassifyConversion(argument.Type, target).IsImplicit
                        )
                )
                {
                    Report(
                        output,
                        method,
                        $"Test case argument {index + 1} cannot be passed to '{target}' in '{method}'."
                    );
                    return;
                }
            }
            string signature = method.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat);
            string argumentsText = string.Join(", ", arguments.Select(Literal));
            string id = assembly + "::" + signature;
            if (parameterized)
                id +=
                    "["
                    + XxHash64.Hash(Encoding.UTF8.GetBytes(argumentsText)).ToString("x16", CultureInfo.InvariantCulture)
                    + "]";
            if (cases.Any(item => item.Id == id))
            {
                Report(output, method, $"Test method '{method}' declares the same parameter case more than once.");
                return;
            }
            FileLinePositionSpan location = method.Locations.First().GetLineSpan();
            cases.Add(
                new Case(
                    id,
                    method.Name + (parameterized ? "(" + argumentsText + ")" : ""),
                    method,
                    options,
                    before,
                    after,
                    arguments,
                    needsInstance,
                    location.Path,
                    location.StartLinePosition.Line + 1
                )
            );
        }

        private static IMethodSymbol[] Hooks(INamedTypeSymbol type, string name) =>
            type.GetMembers()
                .OfType<IMethodSymbol>()
                .Where(method => Attribute(method, name) is not null)
                .OrderBy(method => method.Locations.FirstOrDefault()?.SourceTree?.FilePath, StringComparer.Ordinal)
                .ThenBy(method => method.Locations.FirstOrDefault()?.SourceSpan.Start ?? 0)
                .ToArray();

        private static AttributeData? Attribute(IMethodSymbol method, string name) =>
            method
                .GetAttributes()
                .FirstOrDefault(attribute => attribute.AttributeClass?.ToDisplayString() == AttributePrefix + name);

        private static bool Accessible(ISymbol symbol) =>
            symbol.DeclaredAccessibility is Accessibility.Public or Accessibility.Internal;

        private static bool IsContext(ITypeSymbol type) => type.ToDisplayString() == AttributePrefix + "TestContext";

        private static void Report(SourceProductionContext output, IMethodSymbol method, string message) =>
            output.ReportDiagnostic(Diagnostic.Create(InvalidTest, method.Locations.FirstOrDefault(), message));

        private sealed class Case
        {
            internal Case(
                string id,
                string name,
                IMethodSymbol method,
                AttributeData options,
                IMethodSymbol[] before,
                IMethodSymbol[] after,
                ImmutableArray<TypedConstant> arguments,
                bool needsInstance,
                string file,
                int line
            )
            {
                Id = id;
                Name = name;
                Method = method;
                Options = options;
                Before = before;
                After = after;
                Arguments = arguments;
                NeedsInstance = needsInstance;
                File = file;
                Line = line;
            }

            internal string Id { get; }
            internal string Name { get; }
            internal IMethodSymbol Method { get; }
            internal AttributeData Options { get; }
            internal IMethodSymbol[] Before { get; }
            internal IMethodSymbol[] After { get; }
            internal ImmutableArray<TypedConstant> Arguments { get; }
            internal bool NeedsInstance { get; }
            internal string File { get; }
            internal int Line { get; }
        }

        private static string EmitModule(string module, List<Case> cases)
        {
            int separator = module.LastIndexOf('.');
            var code = new StringBuilder("// <auto-generated/>\n#nullable enable\n");
            code.Append("[assembly: global::Acacia.Testing.TestModuleAttribute(typeof(global::")
                .Append(module)
                .AppendLine("))]");
            code.Append("namespace ").Append(module.Substring(0, separator)).AppendLine(" {");
            code.Append("public static class ").Append(module.Substring(separator + 1)).AppendLine(" {");
            code.AppendLine(
                "public static global::Acacia.Testing.TestCaseDefinition[] GetTests() => new global::Acacia.Testing."
                    + "TestCaseDefinition[] {"
            );
            for (int index = 0; index < cases.Count; index++)
            {
                Case item = cases[index];
                code.AppendLine("new global::Acacia.Testing.TestCaseDefinition(");
                code.Append("new global::Acacia.Testing.TestDescriptor(")
                    .Append(GeneratorStrings.Quote(item.Id))
                    .Append(", ")
                    .Append(GeneratorStrings.Quote(item.Name))
                    .Append(", ")
                    .Append(GeneratorStrings.Quote(item.File))
                    .Append(", ")
                    .Append(item.Line)
                    .AppendLine(",");
                code.AppendLine("new global::Acacia.Testing.TestOptions {");
                foreach (KeyValuePair<string, TypedConstant> option in item.Options.NamedArguments)
                {
                    if (option.Key == "FixedDelta" && option.Value.Value is double delta && delta == 0)
                        continue;
                    code.Append(option.Key).Append(" = ").Append(Literal(option.Value)).AppendLine(",");
                }
                code.AppendLine("},");
                code.Append("new string[] {");
                foreach (
                    AttributeData cover in item
                        .Method.GetAttributes()
                        .Where(attribute =>
                            attribute.AttributeClass?.ToDisplayString() == AttributePrefix + "CoversAttribute"
                        )
                )
                    code.Append(Literal(cover.ConstructorArguments[0])).Append(",");
                code.AppendLine("},");
                code.Append("new object?[] {");
                foreach (TypedConstant argument in item.Arguments)
                    code.Append(Literal(argument)).Append(',');
                code.Append("}), Create_").Append(index).AppendLine("),");
            }
            code.AppendLine("};");
            for (int index = 0; index < cases.Count; index++)
            {
                Case item = cases[index];
                code.Append("private static global::Acacia.Testing.TestInvocation Create_")
                    .Append(index)
                    .AppendLine("() {");
                if (item.NeedsInstance)
                    code.Append("var instance = new ")
                        .Append(item.Method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat))
                        .AppendLine("();");
                code.AppendLine("return new global::Acacia.Testing.TestInvocation(");
                code.Append(Callback(item.Method, item.Arguments.Select(Literal))).AppendLine(",");
                EmitHooks(code, item.Before);
                code.AppendLine(",");
                EmitHooks(code, item.After);
                code.AppendLine(");\n}");
            }
            code.AppendLine("}\n}");
            return code.ToString();
        }

        private static void EmitHooks(StringBuilder code, IEnumerable<IMethodSymbol> hooks)
        {
            code.AppendLine(
                "new global::System.Func<global::Acacia.Testing.TestContext, global::System.Threading.Tasks.Task>[] {"
            );
            foreach (IMethodSymbol hook in hooks)
                code.Append(Callback(hook, Array.Empty<string>())).AppendLine(",");
            code.Append('}');
        }

        private static string Callback(IMethodSymbol method, IEnumerable<string> arguments)
        {
            string target = method.IsStatic
                ? method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                : "instance";
            var parameters = new List<string>();
            if (method.Parameters.Length > 0 && IsContext(method.Parameters[0].Type))
                parameters.Add("context");
            int offset = parameters.Count;
            parameters.AddRange(
                arguments.Select(
                    (argument, index) =>
                        "("
                        + method
                            .Parameters[index + offset]
                            .Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        + ")("
                        + argument
                        + ")"
                )
            );
            string call = target + ".@" + method.Name + "(" + string.Join(", ", parameters) + ")";
            return method.ReturnsVoid
                ? "context => { " + call + "; return global::System.Threading.Tasks.Task.CompletedTask; }"
                : "context => " + call;
        }

        private static string EmitBootstrap(IEnumerable<string> modules)
        {
            var code = new StringBuilder("// <auto-generated/>\n#nullable enable\nnamespace Acacia.Testing {\n");
            code.AppendLine("public static class GeneratedTestBootstrap {");
            code.AppendLine("private static global::Acacia.Testing.TestDispatcher? dispatcher;");
            code.AppendLine("private static global::Acacia.Testing.TestDispatcher CreateDispatcher() {");
            code.AppendLine(
                "var tests = new global::System.Collections.Generic.List<global::Acacia.Testing.TestCaseDefinition>();"
            );
            foreach (string module in modules)
                code.Append("tests.AddRange(").Append(module).AppendLine(".GetTests());");
            code.AppendLine("return new global::Acacia.Testing.TestDispatcher(tests);\n}");
            code.AppendLine(
                "[global::System.Runtime.InteropServices.UnmanagedCallersOnly(EntryPoint = \"managed_test_dispatch\")]"
            );
            code.AppendLine(
                "public static int Dispatch(nint requestPtr, int requestLen, nint responsePtr, int responseCapacity) ="
                    + "> DispatchManaged(requestPtr, requestLen, responsePtr, responseCapacity);"
            );
            code.AppendLine(
                "public static int DispatchManaged(nint requestPtr, int requestLen, nint responsePtr, int "
                    + "responseCapacity) { try { return (dispatcher ??= CreateDispatcher()).Dispatch(requestPtr, "
                    + "requestLen, responsePtr, responseCapacity); } catch (global::System.Exception error) { global::"
                    + "System.Console.Error.WriteLine(error); return -3; } }"
            );
            code.AppendLine("}\n}");
            return code.ToString();
        }

        private static string Literal(TypedConstant constant)
        {
            if (constant.IsNull)
                return "null";
            if (constant.Kind == TypedConstantKind.Array)
                return "new "
                    + constant.Type!.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    + " { "
                    + string.Join(", ", constant.Values.Select(Literal))
                    + " }";
            if (constant.Kind == TypedConstantKind.Type && constant.Value is ITypeSymbol type)
                return "typeof(" + type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat) + ")";
            if (constant.Kind == TypedConstantKind.Enum)
                return "("
                    + constant.Type!.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    + ")"
                    + Convert.ToString(constant.Value, CultureInfo.InvariantCulture);
            return constant.Value switch
            {
                string value => GeneratorStrings.Quote(value),
                char value => SymbolDisplay.FormatLiteral(value, true),
                bool value => value ? "true" : "false",
                float value when float.IsNaN(value) => "float.NaN",
                float value when float.IsPositiveInfinity(value) => "float.PositiveInfinity",
                float value when float.IsNegativeInfinity(value) => "float.NegativeInfinity",
                float value => value.ToString("R", CultureInfo.InvariantCulture) + "F",
                double value when double.IsNaN(value) => "double.NaN",
                double value when double.IsPositiveInfinity(value) => "double.PositiveInfinity",
                double value when double.IsNegativeInfinity(value) => "double.NegativeInfinity",
                double value => value.ToString("R", CultureInfo.InvariantCulture) + "D",
                ulong value => value.ToString(CultureInfo.InvariantCulture) + "UL",
                long value => value.ToString(CultureInfo.InvariantCulture) + "L",
                uint value => value.ToString(CultureInfo.InvariantCulture) + "U",
                _ => Convert.ToString(constant.Value, CultureInfo.InvariantCulture) ?? "null",
            };
        }
    }
}
