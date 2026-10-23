// Roslyn incremental source generator that discovers concrete AcaciaScript
// subclasses and emits ScriptRegistration.g.cs + ScriptFactory.g.cs
// + ScriptSerializer.g.cs + FieldMetadata.g.cs.
// Also reports ACACIA001 diagnostics when callback interfaces are implemented
// on classes that don't inherit from the required base class, and ACACIA002
// diagnostics when a serialized field cannot be represented by the ECS data layer.

using System;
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
    public partial class BehaviourRegistrationGenerator : IIncrementalGenerator
    {
        private const string BehaviourName = "AcaciaScript";
        private const int ManifestSchemaV1 = 1;

        private static readonly Dictionary<string, string> InterfaceConstraints = new Dictionary<string, string>
        {
            { "IAwake", "AcaciaScript" },
            { "IStart", "AcaciaScript" },
            { "IUpdate", "AcaciaScript" },
            { "IFixedUpdate", "AcaciaScript" },
            { "ILateUpdate", "AcaciaScript" },
            { "IOnDestroy", "AcaciaScript" },
            { "IOnEnable", "AcaciaScript" },
            { "IOnDisable", "AcaciaScript" },
            { "IOnApplicationQuit", "AcaciaScript" },
            { "IOnApplicationFocusGained", "AcaciaScript" },
            { "IOnApplicationFocusLost", "AcaciaScript" },
            { "IHandle", "AcaciaScript" },
        };

        private static readonly DiagnosticDescriptor InterfaceMisuseRule = new DiagnosticDescriptor(
            id: "ACACIA001",
            title: "Callback interface requires specific base class",
            messageFormat: "'{0}' implements '{1}' but does not inherit from '{2}'. This interface is only invoked on '{2}' subclasses.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedNativeFieldRule = new DiagnosticDescriptor(
            id: "ACACIA002",
            title: "Unsupported ECS serialized field type",
            messageFormat: "Field '{0}' on '{1}' has unsupported ECS serialized type '{2}'. Use [NonSerialized] to exclude it, or use a supported fixed or dynamic serialized type.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedSerializationFieldRule = new DiagnosticDescriptor(
            id: "ACACIA003",
            title: "Complex field type not supported by NativeAOT serializer",
            messageFormat: "Field '{0}' on '{1}' has complex type '{2}' which is not supported by the NativeAOT hot-reload serializer. This field will reset to default on reload.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor PrivateSerializedFieldRequiresPartialRule = new DiagnosticDescriptor(
            id: "ACACIA004",
            title: "Serialized script fields require a partial script class",
            messageFormat: "'{0}' has serialized field '{1}' and must be declared partial so Acacia can generate field accessors",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedScriptShapeRule = new DiagnosticDescriptor(
            id: "ACACIA005",
            title: "Unsupported script class shape",
            messageFormat: "Script class '{0}' must be a top-level non-generic class",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        // Reported on the entry assembly when it references an assembly that ships
        // AcaciaScript subclasses but was never woven by Acacia (no generated
        // registration facade). Such an assembly is outside the build root / was
        // not built as an Acacia game assembly, so its scripts would silently fail
        // to register at runtime. Loud error instead of a silent partial game.
        private static readonly DiagnosticDescriptor OutsideRootGameAssemblyRule = new DiagnosticDescriptor(
            id: "ACACIA006",
            title: "Referenced game assembly was not woven by Acacia",
            messageFormat: "Referenced assembly '{0}' contains AcaciaScript subclasses or input providers but was not built as an Acacia game assembly, so those types cannot register. Build it through a ProjectReference inside the project's assets/scripts/csharp so it is woven (it needs AcaciaGameAssembly), or remove the reference.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor ConstructorSerializedFieldWriteRule = new DiagnosticDescriptor(
            id: "ACACIA007",
            title: "Constructor writes an ECS-backed serialized field",
            messageFormat: "Constructor on '{0}' writes serialized field '{1}'. Move the value to the field declaration so Acacia can bake it into native defaults, or assign it from a lifecycle callback after the script is attached.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedNativeCollectionInitializerRule = new DiagnosticDescriptor(
            id: "ACACIA008",
            title: "Unsupported native collection initializer",
            messageFormat: "Field '{0}' on '{1}' has a Dictionary/HashSet initializer that cannot be baked into native ECS storage. Use null, default, an empty/default-comparer constructor, or a collection initializer containing deterministic scalar/string/reference values.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InvalidNativeAggregateRule = new DiagnosticDescriptor(
            id: "ACACIA009",
            title: "Invalid native serializable aggregate",
            messageFormat: "Native aggregate '{0}' is invalid: {1}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedNativeAggregateInitializerRule = new DiagnosticDescriptor(
            id: "ACACIA010",
            title: "Unsupported native aggregate initializer",
            messageFormat: "Initializer for native aggregate '{0}' cannot be baked into ECS storage: {1}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor ReferenceStructImplementationRule = new DiagnosticDescriptor(
            id: "ACACIA012",
            title: "Reference contract has a struct implementation",
            messageFormat: "Reference contract '{0}' cannot use struct implementation '{1}'. [Reference] identity requires class instances.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedReferenceContractRule = new DiagnosticDescriptor(
            id: "ACACIA013",
            title: "Unsupported reference contract or implementation",
            messageFormat: "Reference contract on field '{0}' is unsupported: {1}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InvalidReferenceInitializerRule = new DiagnosticDescriptor(
            id: "ACACIA014",
            title: "Invalid reference field initializer",
            messageFormat: "[Reference] field '{0}' must use an implicit null, null, or default declaration initializer and reference objects must be constructed and assigned after declaration",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InvalidReplicatedFieldRule = new DiagnosticDescriptor(
            id: "ACACIA015",
            title: "Replicated field must use native ECS storage",
            messageFormat: "[Replicated] field '{0}' on '{1}' is not an ECS-backed serialized field: {2}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        // FullyQualifiedFormat includes UseSpecialTypes, which returns "float"
        // instead of "global::System.Single". We need the CLR name for lookup.
        private static readonly SymbolDisplayFormat ClrTypeFormat = new SymbolDisplayFormat(
            globalNamespaceStyle: SymbolDisplayGlobalNamespaceStyle.Included,
            typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces,
            genericsOptions: SymbolDisplayGenericsOptions.IncludeTypeParameters);

        private static readonly Dictionary<string, string> SupportedFixedNativeTypes = new Dictionary<string, string>
        {
            { "System.Single", "float" },
            { "System.Int32", "int" },
            { "System.Boolean", "bool" },
            { "System.Byte", "byte" },
            { "System.SByte", "sbyte" },
            { "System.Char", "char" },
            { "System.Double", "double" },
            { "System.Int64", "long" },
            { "System.Int16", "short" },
            { "System.UInt16", "ushort" },
            { "System.UInt32", "uint" },
            { "System.UInt64", "ulong" },
            { "System.Numerics.Vector2", "System.Numerics.Vector2" },
            { "System.Numerics.Vector3", "System.Numerics.Vector3" },
            { "System.Numerics.Vector4", "System.Numerics.Vector4" },
            { "System.Numerics.Quaternion", "System.Numerics.Quaternion" },
        };

        private static readonly HashSet<string> SupportedDynamicScalarTypes = new HashSet<string>
        {
            "System.Int32",
            "System.Single",
            "System.Double",
            "System.Boolean",
            "System.Int64",
            "System.Byte",
            "System.SByte",
            "System.Char",
            "System.Int16",
            "System.UInt16",
            "System.UInt32",
            "System.UInt64",
            "System.String",
            "System.Numerics.Vector2",
            "System.Numerics.Vector3",
            "System.Numerics.Vector4",
            "System.Numerics.Quaternion",
        };

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<BehaviourInfo?> behaviourProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetBehaviourInfo(ctx))
                .Where(static info => info != null);

            IncrementalValueProvider<ImmutableArray<BehaviourInfo?>> collected =
                behaviourProvider.Collect();

            // MSBuild surfaces <CompilerVisibleProperty Include="AcaciaGameAssembly" />
            // as the analyzer config key build_property.AcaciaGameAssembly. The acacia
            // CLI injects <AcaciaGameAssembly>true</AcaciaGameAssembly> into EVERY game
            // csproj (the entry plus any referenced library projects); Acacia.Engine.csproj
            // and Acacia.Engine.Tests.csproj don't set it. Game assemblies expose a
            // public registration facade the entry can drive.
            IncrementalValueProvider<bool> isGameAssemblyProvider =
                context.AnalyzerConfigOptionsProvider.Select(static (provider, _) =>
                {
                    provider.GlobalOptions.TryGetValue("build_property.AcaciaGameAssembly", out string? value);
                    return string.Equals(value, "true", StringComparison.OrdinalIgnoreCase);
                });

            // AcaciaEntryAssembly marks the SINGLE leaf assembly that owns the FFI
            // surface. Only the entry emits GeneratedRuntimeBootstrap, so its
            // [UnmanagedCallersOnly] exports are defined exactly once for the whole
            // game — a second bootstrap in a library assembly would produce duplicate
            // native exports that break the NativeAOT link.
            IncrementalValueProvider<bool> isEntryAssemblyProvider =
                context.AnalyzerConfigOptionsProvider.Select(static (provider, _) =>
                {
                    provider.GlobalOptions.TryGetValue("build_property.AcaciaEntryAssembly", out string? value);
                    return string.Equals(value, "true", StringComparison.OrdinalIgnoreCase);
                });

            IncrementalValueProvider<string?> assemblyNameProvider =
                context.CompilationProvider.Select(static (compilation, _) => compilation.AssemblyName);

            // Walk referenced assemblies once to discover woven game-module facades
            // (to drive their registration from the entry bootstrap) and to flag any
            // referenced assembly that ships scripts but was never woven (ACACIA006).
            IncrementalValueProvider<ReferencedModuleScan> referencedModuleProvider =
                context.CompilationProvider.Select(static (compilation, _) => ScanReferencedModules(compilation));

            context.RegisterSourceOutput(
                collected.Combine(assemblyNameProvider),
                static (spc, input) =>
            {
                List<BehaviourInfo> behaviours = DedupBehaviours(input.Left);

                ReportReferenceViolations(spc, behaviours);
                ReportClassAttributeViolations(spc, behaviours);
                var reportedReplicationViolations = new HashSet<string>(StringComparer.Ordinal);
                foreach (BehaviourInfo behaviour in behaviours)
                {
                    foreach (ReplicatedFieldViolation violation in behaviour.ReplicationViolations)
                    {
                        string key = behaviour.FullyQualifiedName + "\u001f" + violation.FieldName +
                            "\u001f" + violation.Location.SourceTree?.FilePath + "\u001f" +
                            violation.Location.SourceSpan;
                        if (!reportedReplicationViolations.Add(key))
                            continue;
                        spc.ReportDiagnostic(Diagnostic.Create(
                            InvalidReplicatedFieldRule,
                            violation.Location,
                            violation.FieldName,
                            behaviour.FullyQualifiedName,
                            violation.Reason));
                    }
                }

                spc.AddSource("ScriptRegistration.g.cs", SourceText.From(BuildRegistration(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptFactory.g.cs", SourceText.From(BuildFactory(behaviours), Encoding.UTF8));
                spc.AddSource(
                    "ScriptSerializer.g.cs",
                    SourceText.From(
                        BuildSerializer(behaviours, input.Right),
                        Encoding.UTF8));
                spc.AddSource("ScriptFieldAccessors.g.cs", SourceText.From(BuildFieldAccessors(behaviours), Encoding.UTF8));
                spc.AddSource("FieldMetadata.g.cs", SourceText.From(BuildFieldMetadata(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedDescriptorManifest.g.cs", SourceText.From(BuildGeneratedDescriptorManifest(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedBehaviorManifest.g.cs", SourceText.From(BuildBehaviorManifest(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedEcsFieldManifest.g.cs", SourceText.From(BuildEcsFieldManifest(behaviours), Encoding.UTF8));
                spc.AddSource(
                    "ReferenceFactoryRegistration.g.cs",
                    SourceText.From(
                        BuildReferenceFactoryRegistration(DedupReferenceTypes(behaviours)),
                        Encoding.UTF8));

                // ACACIA003 is no longer reported for [Serializable] fields —
                // the generated serializer now handles them with recursive Write/Read helpers.
            });

            // Every game assembly exposes a public registration facade in a
            // per-assembly-unique namespace so the entry can register its scripts
            // across the assembly boundary without `internal` access and without
            // any reflection scan.
            IncrementalValueProvider<(bool IsGameAssembly, string? AssemblyName)> facadeInput =
                isGameAssemblyProvider.Combine(assemblyNameProvider);
            context.RegisterSourceOutput(facadeInput, static (spc, input) =>
            {
                if (!input.IsGameAssembly)
                    return;
                spc.AddSource(
                    "AcaciaGeneratedModule.g.cs",
                    SourceText.From(BuildGeneratedModuleFacade(input.AssemblyName), Encoding.UTF8));
            });

            // The entry assembly emits the FFI bootstrap. It registers its own
            // scripts plus every referenced game module facade, and reports ACACIA006
            // for any referenced assembly that ships AcaciaScript subclasses yet was
            // never woven (missing facade == outside the build root).
            IncrementalValueProvider<(bool IsEntry, ReferencedModuleScan Scan)> bootstrapInput =
                isEntryAssemblyProvider.Combine(referencedModuleProvider);
            context.RegisterSourceOutput(bootstrapInput, static (spc, input) =>
            {
                if (!input.IsEntry)
                    return;
                spc.AddSource(
                    "GeneratedRuntimeBootstrap.g.cs",
                    SourceText.From(BuildRuntimeBootstrap(input.Scan.ModuleFacades), Encoding.UTF8));
                foreach (string unwoven in input.Scan.UnwovenAssemblies)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(OutsideRootGameAssemblyRule, Location.None, unwoven));
                }
            });

            RegisterInputProviders(context, isGameAssemblyProvider);
            RegisterEditorDeclarations(context);

            IncrementalValuesProvider<InterfaceViolation?> violationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetInterfaceViolation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(violationProvider, static (spc, violation) =>
            {
                foreach (var tuple in violation!.Violations)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        InterfaceMisuseRule, violation.Location,
                        violation.ClassName, tuple.InterfaceName, tuple.RequiredBase));
                }
            });

            IncrementalValuesProvider<NativeFieldViolation?> nativeFieldViolationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNativeFieldViolation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(nativeFieldViolationProvider, static (spc, violation) =>
            {
                foreach (var entry in violation!.Fields)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        UnsupportedNativeFieldRule, violation.Location,
                        entry.FieldName, violation.ClassName, entry.TypeName));
                }
            });

            IncrementalValuesProvider<PartialRequirementViolation?> partialViolationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetPartialRequirementViolation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(partialViolationProvider, static (spc, violation) =>
            {
                foreach (var fieldName in violation!.FieldNames)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        PrivateSerializedFieldRequiresPartialRule,
                        violation.Location,
                        violation.ClassName,
                        fieldName));
                }
            });

            IncrementalValuesProvider<UnsupportedScriptShapeViolation?> unsupportedScriptProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetUnsupportedScriptShapeViolation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(unsupportedScriptProvider, static (spc, violation) =>
            {
                spc.ReportDiagnostic(Diagnostic.Create(
                    UnsupportedScriptShapeRule,
                    violation!.Location,
                    violation.ClassName));
            });

            IncrementalValuesProvider<ConstructorFieldWriteViolation?> constructorWriteProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetConstructorFieldWriteViolation(ctx))
                .Where(static violation => violation != null);

            context.RegisterSourceOutput(constructorWriteProvider, static (spc, violation) =>
            {
                foreach (ConstructorFieldWriteSite site in violation!.Sites)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        ConstructorSerializedFieldWriteRule,
                        site.Location,
                        violation.ClassName,
                        site.FieldName));
                }
            });

            IncrementalValuesProvider<NativeCollectionInitializerViolation?> collectionInitializerProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNativeCollectionInitializerViolation(ctx))
                .Where(static violation => violation != null);

            context.RegisterSourceOutput(collectionInitializerProvider, static (spc, violation) =>
            {
                foreach (NativeCollectionInitializerSite site in violation!.Sites)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        UnsupportedNativeCollectionInitializerRule,
                        site.Location,
                        site.FieldName,
                        violation.ClassName));
                }
            });

            IncrementalValuesProvider<NativeAggregateViolation?> aggregateViolationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNativeAggregateViolation(ctx))
                .Where(static violation => violation != null);

            context.RegisterSourceOutput(aggregateViolationProvider, static (spc, violation) =>
            {
                foreach (NativeAggregateViolationSite site in violation!.Sites)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        site.IsInitializer
                            ? UnsupportedNativeAggregateInitializerRule
                            : InvalidNativeAggregateRule,
                        site.Location,
                        site.AggregatePath,
                        site.Message));
                }
            });
        }
    }
}
