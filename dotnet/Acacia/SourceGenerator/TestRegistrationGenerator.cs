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
    }
}
