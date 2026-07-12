// Roslyn incremental source generator that discovers concrete AcaciaScript
// subclasses and emits ScriptRegistration.g.cs + ScriptFactory.g.cs
// + ScriptSerializer.g.cs + FieldMetadata.g.cs.
// Also reports ACACIA001 diagnostics when callback interfaces are implemented
// on classes that don't inherit from the required base class, and ACACIA002
// diagnostics when a serialized field cannot be represented by the ECS data layer.

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public class BehaviourRegistrationGenerator : IIncrementalGenerator
    {
        private const string BehaviourName = "AcaciaScript";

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
            messageFormat: "Referenced assembly '{0}' contains AcaciaScript subclasses but was not built as an Acacia game assembly, so its scripts cannot register. Build it through a ProjectReference inside the project's assets/scripts so it is woven (it needs AcaciaGameAssembly), or remove the reference.",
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

        private static readonly DiagnosticDescriptor InvalidRenamedFromAliasRule = new DiagnosticDescriptor(
            id: "ACACIA011",
            title: "Invalid RenamedFrom alias",
            messageFormat: "RenamedFrom alias on '{0}' is invalid: {1}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private const int MaxExpandedAliasPaths = 4096;
        private const string ReservedScriptMetadataPath = "__acacia";

        // FullyQualifiedFormat includes UseSpecialTypes, which returns "float"
        // instead of "global::System.Single". We need the CLR name for lookup.
        private static readonly SymbolDisplayFormat ClrTypeFormat = new SymbolDisplayFormat(
            globalNamespaceStyle: SymbolDisplayGlobalNamespaceStyle.Included,
            typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces,
            genericsOptions: SymbolDisplayGenericsOptions.IncludeTypeParameters,
            miscellaneousOptions: SymbolDisplayMiscellaneousOptions.EscapeKeywordIdentifiers);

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

            context.RegisterSourceOutput(collected, static (spc, behavioursArray) =>
            {
                List<BehaviourInfo> behaviours = DedupBehaviours(behavioursArray);

                foreach (BehaviourInfo behaviour in behaviours)
                {
                    foreach (RenamedFromViolation violation in behaviour.RenamedFromViolations)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            InvalidRenamedFromAliasRule,
                            violation.Location,
                            violation.Owner,
                            violation.Message));
                    }
                }
                ReportTypeAliasCollisions(spc, behaviours);

                spc.AddSource("ScriptRegistration.g.cs", SourceText.From(BuildRegistration(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptFactory.g.cs", SourceText.From(BuildFactory(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptSerializer.g.cs", SourceText.From(BuildSerializer(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptFieldAccessors.g.cs", SourceText.From(BuildFieldAccessors(behaviours), Encoding.UTF8));
                spc.AddSource("FieldMetadata.g.cs", SourceText.From(BuildFieldMetadata(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedDescriptorManifest.g.cs", SourceText.From(BuildGeneratedDescriptorManifest(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedBehaviorManifest.g.cs", SourceText.From(BuildBehaviorManifest(behaviours), Encoding.UTF8));
                spc.AddSource("GeneratedEcsFieldManifest.g.cs", SourceText.From(BuildEcsFieldManifest(behaviours), Encoding.UTF8));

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

        private static BehaviourInfo? GetBehaviourInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            if (!InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);
            string dimension = GetScriptDimension(symbol);

            byte[] nameBytes = Encoding.UTF8.GetBytes(fullyQualifiedName);
            ulong typeId = XxHash64.Hash(nameBytes);

            byte callbackMask = ComputeCallbackMask(symbol);

            int executionOrder = 0;
            List<ulong> requiredComponentTypeIds = new List<ulong>();
            List<string> requiredComponentNames = new List<string>();
            bool disallowMultiple = false;

            foreach (var attr in symbol.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;

                if (attrName == "ExecutionOrderAttribute" &&
                    attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is int order)
                {
                    executionOrder = order;
                }
                else if (attrName == "RequireComponentAttribute" &&
                    attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is INamedTypeSymbol reqType)
                {
                    string reqFqn = reqType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Replace("global::", string.Empty);
                    byte[] reqBytes = Encoding.UTF8.GetBytes(reqFqn);
                    ulong reqTypeId = XxHash64.Hash(reqBytes);
                    requiredComponentTypeIds.Add(reqTypeId);
                    requiredComponentNames.Add(reqType.Name);
                }
                else if (attrName == "DisallowMultipleComponentAttribute")
                {
                    disallowMultiple = true;
                }
            }

            Compilation compilation = ctx.SemanticModel.Compilation;
            List<FixedNativeFieldInfo> fixedNativeFields = CollectFixedNativeFields(symbol, compilation);
            List<SerializableFieldInfo> dynamicFields = CollectDynamicFields(symbol, compilation);
            List<SerializableFieldInfo> serializableFields = CollectSerializableFields(symbol, compilation);
            List<AggregateFieldInfo> aggregateFields = CollectAggregateFields(symbol);

            var aliasAnalysis = new RenamedFromAnalysis(symbol, fullyQualifiedName);
            IReadOnlyList<string> typeAliases = aliasAnalysis.ReadTypeAliases();
            aliasAnalysis.ApplyFieldAliases(fixedNativeFields, dynamicFields, aggregateFields);

            bool isPartial = classDecl.Modifiers.Any(SyntaxKind.PartialKeyword);
            return new BehaviourInfo(fullyQualifiedName, codeQualifiedName, AccessibilityKeyword(symbol.DeclaredAccessibility), typeId, callbackMask, executionOrder, dimension, fixedNativeFields, dynamicFields, serializableFields, aggregateFields, isPartial, classDecl.Identifier.GetLocation(), requiredComponentTypeIds, requiredComponentNames, disallowMultiple, typeAliases, aliasAnalysis.Violations);
        }

        /// <summary>
        /// Unified field discovery. Collects fields stored in the fixed native blob:
        /// - Public instance fields (not static, not const) -> ECS-backed unless [NonSerialized]
        /// - [SerializeField] private/internal fields -> ECS-backed unless [NonSerialized]
        /// - [NonSerialized] fields -> excluded from everything
        /// - Fixed-size unmanaged types are stored in the script field blob.
        /// - Dynamic types are collected separately for DynamicScriptFields.
        /// </summary>
        private const int MaxAggregateDepth = 16;

        private static bool IsSerializableAggregateType(ITypeSymbol type)
        {
            return (type.TypeKind == TypeKind.Class || type.TypeKind == TypeKind.Struct) &&
                HasSerializableAttribute(type);
        }

        private static bool TryAnalyzeAggregateType(
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            out List<AggregateLeafInfo> leaves,
            out string error)
        {
            leaves = new List<AggregateLeafInfo>();
            var active = new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default);
            var path = new List<string>();
            return TryAnalyzeAggregateTypeRecursive(
                type,
                collectionRole,
                rootPath,
                path,
                active,
                0,
                leaves,
                out error);
        }

        private static bool TryAnalyzeAggregateTypeRecursive(
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            List<string> path,
            HashSet<INamedTypeSymbol> active,
            int depth,
            List<AggregateLeafInfo> leaves,
            out string error)
        {
            string currentPath = path.Count == 0
                ? rootPath
                : rootPath + "." + string.Join(".", path);
            string displayType = type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);

            if (depth >= MaxAggregateDepth)
            {
                error = $"aggregate path '{currentPath}' of type '{displayType}' exceeds the maximum nesting depth of {MaxAggregateDepth}";
                return false;
            }

            if (!active.Add(type))
            {
                error = $"aggregate path '{currentPath}' contains a cycle through type '{displayType}'";
                return false;
            }

            if (collectionRole && type.TypeKind != TypeKind.Struct)
            {
                error = $"aggregate collection role '{currentPath}' uses class type '{displayType}'; only [Serializable] structs are supported";
                active.Remove(type);
                return false;
            }

            if (!TryValidateAggregateHierarchy(type, currentPath, out error))
            {
                active.Remove(type);
                return false;
            }

            if (type.TypeKind == TypeKind.Class)
            {
                if (type.IsAbstract)
                {
                    error = $"aggregate path '{currentPath}' uses abstract class '{displayType}'";
                    active.Remove(type);
                    return false;
                }
            }

            int leafCountBeforeType = leaves.Count;
            foreach (IFieldSymbol field in GetSerializableAggregateFields(type))
            {
                path.Add(field.Name);
                string fieldPath = rootPath + "." + string.Join(".", path);

                if (IsSerializableAggregateType(field.Type) && field.Type is INamedTypeSymbol nestedAggregate)
                {
                    if (!TryAnalyzeAggregateTypeRecursive(
                        nestedAggregate,
                        collectionRole,
                        rootPath,
                        path,
                        active,
                        depth + 1,
                        leaves,
                        out error))
                    {
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }
                    path.RemoveAt(path.Count - 1);
                    continue;
                }

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                SerializableFieldInfo? info = ClassifySerializableField(
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    depth + 1,
                    useAccessor: false);

                bool isFixedLeaf = IsFixedNativeField(field);
                bool isDynamicLeaf = info != null && IsNativeBackedDynamicField(info);
                if (collectionRole)
                {
                    if (info != null &&
                        (info.Category == "array" || info.Category == "list" ||
                            info.Category == "dictionary" || info.Category == "hashSet"))
                    {
                        error = $"aggregate collection layout '{fieldPath}' contains nested collection type '{fullTypeName}'";
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }

                    if (!IsAggregateLayoutLeaf(info, field))
                    {
                        error = $"aggregate collection layout '{fieldPath}' has unsupported leaf type '{fullTypeName}'";
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }
                }
                else if (!isFixedLeaf && !isDynamicLeaf)
                {
                    error = $"aggregate path '{fieldPath}' has unsupported ECS leaf type '{fullTypeName}'";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                if (info == null)
                {
                    error = $"aggregate path '{fieldPath}' has unsupported serialized leaf type '{fullTypeName}'";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                leaves.Add(new AggregateLeafInfo(path.ToArray(), field, info));
                path.RemoveAt(path.Count - 1);
            }

            if (leaves.Count == leafCountBeforeType)
            {
                error = $"aggregate path '{currentPath}' of type '{displayType}' contains no serialized leaves";
                active.Remove(type);
                return false;
            }

            active.Remove(type);
            error = string.Empty;
            return true;
        }

        private static bool TryValidateAggregateHierarchy(
            INamedTypeSymbol type,
            string currentPath,
            out string error)
        {
            List<INamedTypeSymbol> hierarchy = GetAggregateHierarchy(type);
            var serializedFields = new Dictionary<string, IFieldSymbol>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol hierarchyType in hierarchy)
            {
                string hierarchyTypeName = hierarchyType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                if (!HasSerializableAttribute(hierarchyType))
                {
                    error = $"aggregate path '{currentPath}' uses type '{type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty)}' with non-[Serializable] base type '{hierarchyTypeName}'";
                    return false;
                }

                if (hierarchyType.TypeKind == TypeKind.Class)
                {
                    bool hasParameterlessConstructor = hierarchyType.InstanceConstructors.Any(
                        constructor => constructor.Parameters.Length == 0);
                    if (!hasParameterlessConstructor)
                    {
                        error = $"aggregate path '{currentPath}' uses class '{hierarchyTypeName}' without a parameterless constructor";
                        return false;
                    }
                }

                if (HasNonTrivialParameterlessConstructor(hierarchyType))
                {
                    error = $"aggregate path '{currentPath}' uses type '{hierarchyTypeName}' whose parameterless constructor contains executable code";
                    return false;
                }

                foreach (IFieldSymbol field in hierarchyType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!IsSerializableAggregateField(field))
                        continue;
                    if (serializedFields.TryGetValue(field.Name, out IFieldSymbol? hiddenField))
                    {
                        string hiddenTypeName = hiddenField.ContainingType.ToDisplayString(ClrTypeFormat)
                            .Replace("global::", string.Empty);
                        error = $"aggregate path '{currentPath}.{field.Name}' has hidden duplicate serialized field name '{field.Name}' across aggregate types '{hiddenTypeName}' and '{hierarchyTypeName}'";
                        return false;
                    }
                    serializedFields.Add(field.Name, field);
                }
            }

            error = string.Empty;
            return true;
        }

        private static List<INamedTypeSymbol> GetAggregateHierarchy(INamedTypeSymbol type)
        {
            var hierarchy = new List<INamedTypeSymbol>();
            INamedTypeSymbol? current = type;
            while (current != null && !IsAggregateHierarchyTerminator(current))
            {
                hierarchy.Add(current);
                current = current.BaseType;
            }
            hierarchy.Reverse();
            return hierarchy;
        }

        private static bool IsAggregateHierarchyTerminator(INamedTypeSymbol type)
        {
            if (type.SpecialType == SpecialType.System_Object)
                return true;
            return type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty) ==
                "System.ValueType";
        }

        private static bool HasNonTrivialParameterlessConstructor(INamedTypeSymbol type)
        {
            IMethodSymbol? constructor = type.InstanceConstructors.FirstOrDefault(
                candidate => candidate.Parameters.Length == 0);
            if (constructor == null || constructor.IsImplicitlyDeclared)
                return false;
            if (constructor.DeclaringSyntaxReferences.Length == 0)
                return true;

            foreach (SyntaxReference syntaxReference in constructor.DeclaringSyntaxReferences)
            {
                if (syntaxReference.GetSyntax() is not ConstructorDeclarationSyntax declaration)
                    return true;
                if (declaration.Initializer != null ||
                    declaration.ExpressionBody != null ||
                    (declaration.Body != null && declaration.Body.Statements.Count > 0))
                {
                    return true;
                }
            }
            return false;
        }

        private static IEnumerable<IFieldSymbol> GetSerializableAggregateFields(INamedTypeSymbol type)
        {
            var hierarchy = new Stack<INamedTypeSymbol>();
            INamedTypeSymbol? current = type;
            while (current != null && !IsAggregateHierarchyTerminator(current))
            {
                hierarchy.Push(current);
                current = current.BaseType;
            }

            var seenNames = new HashSet<string>();
            while (hierarchy.Count > 0)
            {
                INamedTypeSymbol declaringType = hierarchy.Pop();
                foreach (IFieldSymbol field in declaringType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!IsSerializableAggregateField(field))
                        continue;
                    if (seenNames.Add(field.Name))
                        yield return field;
                }
            }
        }

        private static bool IsSerializableAggregateField(IFieldSymbol field)
        {
            if (field.IsStatic || field.IsConst || field.IsReadOnly ||
                HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
            {
                return false;
            }
            return field.DeclaredAccessibility == Accessibility.Public ||
                HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
        }

        private static bool IsAggregateLayoutLeaf(SerializableFieldInfo? info, IFieldSymbol field)
        {
            if (info == null)
                return false;
            if (IsFixedNativeField(field))
                return true;
            return info.Category == "string";
        }

        private static List<FixedNativeFieldInfo> CollectFixedNativeFields(INamedTypeSymbol symbol, Compilation compilation)
        {
            List<FixedNativeFieldInfo> fixedNativeFields = new List<FixedNativeFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != "AcaciaScript")
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;

                    // [NonSerialized] -> excluded from everything
                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
                    bool useAccessor = RequiresFieldAccessor(field);

                    // Not serialized: non-public without [SerializeField]. Inherited non-public fields
                    // must be protected so generated partial accessors on the derived script can reach them.
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }

                    if (field.Type is INamedTypeSymbol aggregateType &&
                        IsSerializableAggregateType(field.Type))
                    {
                        if (TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _))
                        {
                            IReadOnlyDictionary<string, FieldDefaultInfo> defaults =
                                GetAggregateLeafDefaults(field, aggregateLeaves, compilation);
                            foreach (AggregateLeafInfo leaf in aggregateLeaves)
                            {
                                if (!IsFixedNativeField(leaf.Field))
                                    continue;
                                string[] memberPath = new[] { field.Name }
                                    .Concat(leaf.RelativePath)
                                    .ToArray();
                                string canonicalName = string.Join(".", memberPath);
                                FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                                FixedNativeFieldInfo? flattened = CreateFixedNativeFieldInfo(
                                    leaf.Field,
                                    canonicalName,
                                    memberPath,
                                    leafDefault,
                                    useAccessor: false);
                                if (flattened != null)
                                    fixedNativeFields.Add(flattened);
                            }
                        }
                        continue;
                    }

                    FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);

                    FixedNativeFieldInfo? directNative = CreateFixedNativeFieldInfo(
                        field,
                        field.Name,
                        new[] { field.Name },
                        fieldDefault,
                        useAccessor);
                    if (directNative != null)
                    {
                        fixedNativeFields.Add(directNative);
                        continue;
                    }

                    // Variable-size fields are handled by CollectDynamicFields; unsupported
                    // fields are caught by the violation checker.
                }
                current = current.BaseType;
            }
            return fixedNativeFields;
        }

        private static FixedNativeFieldInfo? CreateFixedNativeFieldInfo(
            IFieldSymbol field,
            string name,
            IReadOnlyList<string> memberPath,
            FieldDefaultInfo fieldDefault,
            bool useAccessor)
        {
            string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);

            if (TryGetAssetRefType(field.Type, out _, out _))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "assetRef",
                    assetRefTypeName: codeTypeName,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (IsNodeType(field.Type))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "nodeRef",
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (field.Type is INamedTypeSymbol componentType && InheritsFrom(componentType, "Component"))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "componentRef",
                    refComponentTypeName: codeTypeName,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (field.Type.TypeKind == TypeKind.Enum && field.Type is INamedTypeSymbol enumType &&
                enumType.EnumUnderlyingType != null)
            {
                string underlyingName = enumType.EnumUnderlyingType
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                if (SupportedFixedNativeTypes.TryGetValue(underlyingName, out string? mappedName))
                {
                    return new FixedNativeFieldInfo(
                        name,
                        mappedName,
                        codeTypeName,
                        isEnum: true,
                        useAccessor: useAccessor,
                        hasInitializer: fieldDefault.HasInitializer,
                        defaultValueJson: fieldDefault.DefaultValueJson,
                        memberPath: memberPath);
                }
            }

            if (SupportedFixedNativeTypes.TryGetValue(fullTypeName, out string? mapped))
            {
                return new FixedNativeFieldInfo(
                    name,
                    mapped,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            return null;
        }

        private static List<SerializableFieldInfo> CollectDynamicFields(INamedTypeSymbol symbol, Compilation compilation)
        {
            List<SerializableFieldInfo> dynamicFields = new List<SerializableFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != "AcaciaScript")
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;

                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");

                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }

                    if (field.Type is INamedTypeSymbol aggregateType &&
                        IsSerializableAggregateType(field.Type))
                    {
                        if (TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _))
                        {
                            IReadOnlyDictionary<string, FieldDefaultInfo> defaults =
                                GetAggregateLeafDefaults(field, aggregateLeaves, compilation);
                            foreach (AggregateLeafInfo leaf in aggregateLeaves)
                            {
                                if (IsFixedNativeField(leaf.Field))
                                    continue;
                                string[] memberPath = new[] { field.Name }
                                    .Concat(leaf.RelativePath)
                                    .ToArray();
                                string canonicalName = string.Join(".", memberPath);
                                string leafCodeTypeName = leaf.Field.Type.ToDisplayString(
                                    SymbolDisplayFormat.FullyQualifiedFormat);
                                string leafFullTypeName = leaf.Field.Type.ToDisplayString(ClrTypeFormat)
                                    .Replace("global::", string.Empty);
                                SerializableFieldInfo? flattened = ClassifySerializableField(
                                    canonicalName,
                                    leafCodeTypeName,
                                    leafFullTypeName,
                                    leaf.Field.Type,
                                    useAccessor: false,
                                    depth: 0);
                                if (flattened == null || !IsNativeBackedDynamicField(flattened))
                                    continue;
                                FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                                flattened.SetMemberPath(memberPath);
                                flattened.SetDefaultValue(
                                    leafDefault.HasInitializer,
                                    leafDefault.DefaultValueJson,
                                    leafDefault.DescriptorDefaultValueJson);
                                dynamicFields.Add(flattened);
                            }
                        }
                        continue;
                    }

                    if (IsFixedNativeField(field))
                        continue;

                    string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                        .Replace("global::", string.Empty);

                    SerializableFieldInfo? info = ClassifySerializableField(
                        field.Name,
                        codeTypeName,
                        fullTypeName,
                        field.Type,
                        useAccessor: RequiresFieldAccessor(field));
                    if (info != null && IsNativeBackedDynamicField(info))
                    {
                        FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);
                        info.SetDefaultValue(
                            fieldDefault.HasInitializer,
                            fieldDefault.DefaultValueJson,
                            fieldDefault.DescriptorDefaultValueJson);
                        dynamicFields.Add(info);
                    }
                }
                current = current.BaseType;
            }
            return dynamicFields;
        }

        private static List<AggregateFieldInfo> CollectAggregateFields(INamedTypeSymbol symbol)
        {
            var aggregateFields = new List<AggregateFieldInfo>();
            var seenPaths = new HashSet<string>(StringComparer.Ordinal);
            var seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != "AcaciaScript")
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>())
                {
                    if (field.IsStatic || field.IsConst || !seenNames.Add(field.Name))
                        continue;
                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                        continue;
                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }
                    if (field.Type is not INamedTypeSymbol aggregateType ||
                        !IsSerializableAggregateType(field.Type) ||
                        !TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out _,
                            out _))
                    {
                        continue;
                    }

                    AddAggregateFieldInfos(
                        aggregateFields,
                        seenPaths,
                        aggregateType,
                        new List<string> { field.Name });
                }
                current = current.BaseType;
            }
            return aggregateFields;
        }

        private static void AddAggregateFieldInfos(
            List<AggregateFieldInfo> aggregateFields,
            HashSet<string> seenPaths,
            INamedTypeSymbol aggregateType,
            List<string> memberPath)
        {
            string canonicalName = string.Join(".", memberPath);
            if (seenPaths.Add(canonicalName))
            {
                aggregateFields.Add(new AggregateFieldInfo(
                    canonicalName,
                    memberPath.ToArray(),
                    aggregateType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty),
                    aggregateType.IsValueType));
            }

            foreach (IFieldSymbol field in GetSerializableAggregateFields(aggregateType))
            {
                if (field.Type is not INamedTypeSymbol nestedType ||
                    !IsSerializableAggregateType(field.Type))
                {
                    continue;
                }
                memberPath.Add(field.Name);
                AddAggregateFieldInfos(aggregateFields, seenPaths, nestedType, memberPath);
                memberPath.RemoveAt(memberPath.Count - 1);
            }
        }

        private static void ReportTypeAliasCollisions(
            SourceProductionContext context,
            IReadOnlyList<BehaviourInfo> behaviours)
        {
            var ownersById = new Dictionary<ulong, string>();
            var reported = new HashSet<string>(StringComparer.Ordinal);
            foreach (BehaviourInfo behaviour in behaviours.OrderBy(
                behaviour => behaviour.FullyQualifiedName,
                StringComparer.Ordinal))
            {
                Add(behaviour.TypeId, behaviour.FullyQualifiedName, behaviour);
                foreach (string alias in behaviour.TypeAliases)
                {
                    Add(
                        XxHash64.Hash(Encoding.UTF8.GetBytes(alias)),
                        $"alias '{alias}' for {behaviour.FullyQualifiedName}",
                        behaviour);
                }
            }

            void Add(ulong typeId, string owner, BehaviourInfo behaviour)
            {
                if (!ownersById.TryGetValue(typeId, out string? previous))
                {
                    ownersById.Add(typeId, owner);
                    return;
                }
                string message =
                    $"type ID 0x{typeId:X16} is claimed by both {previous} and {owner}";
                if (!reported.Add(message))
                    return;
                context.ReportDiagnostic(Diagnostic.Create(
                    InvalidRenamedFromAliasRule,
                    behaviour.Location ?? Location.None,
                    behaviour.FullyQualifiedName,
                    message));
            }
        }

        private sealed class RenamedFromAnalysis
        {
            private const string AttributeFullName = "global::Acacia.Engine.RenamedFromAttribute";
            private readonly INamedTypeSymbol _scriptType;
            private readonly string _scriptName;
            private readonly Dictionary<IFieldSymbol, IReadOnlyList<string>> _fieldAliases =
                new Dictionary<IFieldSymbol, IReadOnlyList<string>>(SymbolEqualityComparer.Default);
            private readonly HashSet<string> _reported = new HashSet<string>(StringComparer.Ordinal);

            public List<RenamedFromViolation> Violations { get; } =
                new List<RenamedFromViolation>();

            public RenamedFromAnalysis(INamedTypeSymbol scriptType, string scriptName)
            {
                _scriptType = scriptType;
                _scriptName = scriptName;
            }

            public IReadOnlyList<string> ReadTypeAliases()
            {
                var aliases = ReadAliases(_scriptType, _scriptName, typeAlias: true);
                ulong canonicalId = XxHash64.Hash(Encoding.UTF8.GetBytes(_scriptName));
                var ids = new Dictionary<ulong, string>();
                foreach (string alias in aliases)
                {
                    ulong aliasId = XxHash64.Hash(Encoding.UTF8.GetBytes(alias));
                    if (aliasId == canonicalId)
                    {
                        Report(
                            _scriptName,
                            $"type alias '{alias}' hashes to the current type ID 0x{canonicalId:X16}",
                            SymbolLocation(_scriptType));
                    }
                    else if (ids.TryGetValue(aliasId, out string? previous))
                    {
                        Report(
                            _scriptName,
                            $"type aliases '{previous}' and '{alias}' hash to the same type ID 0x{aliasId:X16}",
                            SymbolLocation(_scriptType));
                    }
                    else
                    {
                        ids.Add(aliasId, alias);
                    }
                }
                return aliases;
            }

            public void ApplyFieldAliases(
                IReadOnlyList<FixedNativeFieldInfo> fixedFields,
                IReadOnlyList<SerializableFieldInfo> dynamicFields,
                IReadOnlyList<AggregateFieldInfo> aggregateFields)
            {
                foreach (FixedNativeFieldInfo field in fixedFields)
                    field.SetAliases(ExpandMemberPath(field.MemberPath, field.Name));

                foreach (SerializableFieldInfo field in dynamicFields)
                {
                    field.SetAliases(ExpandMemberPath(field.MemberPath, field.Name));
                    ApplyRoleAliases(field);
                }

                foreach (AggregateFieldInfo field in aggregateFields)
                    field.SetAliases(ExpandMemberPath(field.MemberPath, field.Name));

                ValidateStoredLeafPaths(fixedFields, dynamicFields);
                ValidateAggregatePaths(aggregateFields);
            }

            private IReadOnlyList<string> ExpandMemberPath(
                IReadOnlyList<string> memberPath,
                string owner)
            {
                if (!TryResolveMemberPath(_scriptType, memberPath, scriptRoot: true, out List<IFieldSymbol> fields))
                {
                    Report(owner, "canonical memberPath does not resolve to compiled fields", SymbolLocation(_scriptType));
                    return Array.Empty<string>();
                }
                return ExpandFieldPath(fields, owner);
            }

            private IReadOnlyList<string> ExpandFieldPath(
                IReadOnlyList<IFieldSymbol> fields,
                string owner)
            {
                long acceptedCount = 1;
                var options = new List<IReadOnlyList<string>>(fields.Count);
                foreach (IFieldSymbol field in fields)
                {
                    IReadOnlyList<string> aliases = FieldAliases(field);
                    acceptedCount = checked(acceptedCount * (aliases.Count + 1L));
                    if (acceptedCount > MaxExpandedAliasPaths)
                    {
                        Report(
                            owner,
                            $"Cartesian alias expansion has {acceptedCount} accepted paths; the maximum is {MaxExpandedAliasPaths}",
                            SymbolLocation(field));
                        return Array.Empty<string>();
                    }
                    var segmentOptions = new List<string>(aliases.Count + 1) { field.Name };
                    segmentOptions.AddRange(aliases);
                    options.Add(segmentOptions);
                }

                var paths = new List<string[]> { Array.Empty<string>() };
                foreach (IReadOnlyList<string> segmentOptions in options)
                {
                    var next = new List<string[]>(paths.Count * segmentOptions.Count);
                    foreach (string[] prefix in paths)
                    {
                        foreach (string segment in segmentOptions)
                        {
                            var path = new string[prefix.Length + 1];
                            Array.Copy(prefix, path, prefix.Length);
                            path[path.Length - 1] = segment;
                            next.Add(path);
                        }
                    }
                    paths = next;
                }

                string canonical = string.Join(".", fields.Select(field => field.Name));
                return paths
                    .Select(path => string.Join(".", path))
                    .Where(path => !string.Equals(path, canonical, StringComparison.Ordinal))
                    .Distinct(StringComparer.Ordinal)
                    .OrderBy(path => path, StringComparer.Ordinal)
                    .ToArray();
            }

            private IReadOnlyList<string> FieldAliases(IFieldSymbol field)
            {
                if (_fieldAliases.TryGetValue(field, out IReadOnlyList<string>? aliases))
                    return aliases;
                aliases = ReadAliases(field, field.Name, typeAlias: false);
                _fieldAliases.Add(field, aliases);
                return aliases;
            }

            private IReadOnlyList<string> ReadAliases(ISymbol symbol, string owner, bool typeAlias)
            {
                var aliases = new List<string>();
                var seen = new HashSet<string>(StringComparer.Ordinal);
                foreach (AttributeData attribute in symbol.GetAttributes())
                {
                    if (!string.Equals(
                        attribute.AttributeClass?.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        AttributeFullName,
                        StringComparison.Ordinal))
                    {
                        continue;
                    }

                    Location location = AttributeLocation(attribute, symbol);
                    if (attribute.ConstructorArguments.Length != 1 ||
                        attribute.ConstructorArguments[0].Value is not string alias)
                    {
                        Report(owner, "the alias must be a non-null constant string", location);
                        continue;
                    }
                    if (alias.Length == 0 || !string.Equals(alias, alias.Trim(), StringComparison.Ordinal))
                    {
                        Report(owner, "the alias must not be empty or surrounded by whitespace", location);
                        continue;
                    }
                    if (typeAlias ? !IsValidTypeName(alias) : !IsValidIdentifierSegment(alias))
                    {
                        Report(
                            owner,
                            typeAlias
                                ? $"'{alias}' is not a prior fully-qualified Acacia type name"
                                : $"'{alias}' is not a single prior CLR field-name segment",
                            location);
                        continue;
                    }
                    string current = typeAlias ? _scriptName : symbol.Name;
                    if (string.Equals(alias, current, StringComparison.Ordinal))
                    {
                        Report(owner, $"'{alias}' is already the current name", location);
                        continue;
                    }
                    if (!seen.Add(alias))
                    {
                        Report(owner, $"'{alias}' is declared more than once", location);
                        continue;
                    }
                    aliases.Add(alias);
                }
                aliases.Sort(StringComparer.Ordinal);
                return aliases;
            }

            private void ApplyRoleAliases(SerializableFieldInfo field)
            {
                IFieldSymbol? storageField = ResolveMemberPathLeaf(field.MemberPath);
                if (storageField == null)
                    return;

                ITypeSymbol? elementType = null;
                ITypeSymbol? keyType = null;
                ITypeSymbol? valueType = null;
                if (storageField.Type is IArrayTypeSymbol array)
                {
                    elementType = array.ElementType;
                }
                else if (storageField.Type is INamedTypeSymbol named && named.IsGenericType)
                {
                    if (field.Category is "list" or "hashSet")
                        elementType = named.TypeArguments[0];
                    else if (field.Category == "dictionary")
                    {
                        keyType = named.TypeArguments[0];
                        valueType = named.TypeArguments[1];
                    }
                }

                field.SetLayoutAliases(
                    BuildRoleAliasMap(elementType, field.ElementSubFields, field.Name, "element"),
                    BuildRoleAliasMap(keyType, field.KeySubFields, field.Name, "key"),
                    BuildRoleAliasMap(valueType, field.ValueSubFields, field.Name, "value"));
            }

            private IReadOnlyDictionary<string, IReadOnlyList<string>> BuildRoleAliasMap(
                ITypeSymbol? roleType,
                List<SerializableFieldInfo>? fields,
                string owner,
                string role)
            {
                var result = new Dictionary<string, IReadOnlyList<string>>(StringComparer.Ordinal);
                if (roleType is not INamedTypeSymbol named || fields == null)
                    return result;

                foreach (string path in AggregateLayoutLeafPaths(fields, string.Empty))
                {
                    string[] segments = path.Split('.');
                    if (!TryResolveMemberPath(named, segments, scriptRoot: false, out List<IFieldSymbol> resolved))
                    {
                        Report(owner, $"{role} layout path '{path}' does not resolve", SymbolLocation(named));
                        continue;
                    }
                    result.Add(path, ExpandFieldPath(resolved, $"{owner}.{role}.{path}"));
                }
                ValidateAcceptedPaths(
                    result.SelectMany(pair => new[] { pair.Key }.Concat(pair.Value)
                        .Select(path => (Path: path, Owner: $"{owner}.{role}.{pair.Key}"))),
                    rejectPrefixes: true);
                return result;
            }

            private static IEnumerable<string> AggregateLayoutLeafPaths(
                IReadOnlyList<SerializableFieldInfo> fields,
                string prefix)
            {
                foreach (SerializableFieldInfo field in fields)
                {
                    string path = prefix.Length == 0 ? field.Name : prefix + "." + field.Name;
                    if (field.Category == "serializable" && field.SubFields != null)
                    {
                        foreach (string nested in AggregateLayoutLeafPaths(field.SubFields, path))
                            yield return nested;
                    }
                    else
                    {
                        yield return path;
                    }
                }
            }

            private void ValidateStoredLeafPaths(
                IReadOnlyList<FixedNativeFieldInfo> fixedFields,
                IReadOnlyList<SerializableFieldInfo> dynamicFields)
            {
                (string Path, string Owner)[] paths = fixedFields
                    .SelectMany(field => new[] { field.Name }.Concat(field.Aliases)
                        .Select(path => (path, field.Name)))
                    .Concat(dynamicFields.SelectMany(field =>
                        new[] { field.Name }.Concat(field.Aliases)
                            .Select(path => (path, field.Name))))
                    .ToArray();
                foreach ((string path, string owner) in paths)
                {
                    if (!UsesReservedScriptMetadataPath(path))
                        continue;
                    Report(
                        owner,
                        $"accepted path '{path}' uses the reserved script metadata namespace " +
                            $"'{ReservedScriptMetadataPath}'",
                        SymbolLocation(_scriptType));
                }
                ValidateAcceptedPaths(paths, rejectPrefixes: true);
            }

            private static bool UsesReservedScriptMetadataPath(string path)
                => string.Equals(path, ReservedScriptMetadataPath, StringComparison.Ordinal) ||
                   path.StartsWith(ReservedScriptMetadataPath + ".", StringComparison.Ordinal);

            private void ValidateAggregatePaths(IReadOnlyList<AggregateFieldInfo> aggregateFields)
            {
                IEnumerable<(string Path, string Owner)> paths = aggregateFields.SelectMany(field =>
                    new[] { field.Name }.Concat(field.Aliases)
                        .Select(path => (path, field.Name)));
                ValidateAcceptedPaths(paths, rejectPrefixes: false);
            }

            private void ValidateAcceptedPaths(
                IEnumerable<(string Path, string Owner)> paths,
                bool rejectPrefixes)
            {
                var ordered = paths
                    .OrderBy(item => item.Path, StringComparer.Ordinal)
                    .ThenBy(item => item.Owner, StringComparer.Ordinal)
                    .ToArray();
                for (int i = 0; i < ordered.Length; i++)
                {
                    for (int j = i + 1; j < ordered.Length; j++)
                    {
                        bool equal = string.Equals(
                            ordered[i].Path,
                            ordered[j].Path,
                            StringComparison.Ordinal);
                        bool prefix = rejectPrefixes &&
                            (ordered[j].Path.StartsWith(ordered[i].Path + ".", StringComparison.Ordinal) ||
                             ordered[i].Path.StartsWith(ordered[j].Path + ".", StringComparison.Ordinal));
                        if (!equal && !prefix)
                            continue;
                        if (string.Equals(ordered[i].Owner, ordered[j].Owner, StringComparison.Ordinal))
                            continue;
                        Report(
                            ordered[j].Owner,
                            $"accepted path '{ordered[j].Path}' conflicts with '{ordered[i].Path}' from '{ordered[i].Owner}'",
                            SymbolLocation(_scriptType));
                    }
                }
            }

            private IFieldSymbol? ResolveMemberPathLeaf(IReadOnlyList<string> path)
            {
                return TryResolveMemberPath(_scriptType, path, scriptRoot: true, out List<IFieldSymbol> fields)
                    ? fields[fields.Count - 1]
                    : null;
            }

            private static bool TryResolveMemberPath(
                INamedTypeSymbol root,
                IReadOnlyList<string> path,
                bool scriptRoot,
                out List<IFieldSymbol> fields)
            {
                fields = new List<IFieldSymbol>(path.Count);
                INamedTypeSymbol current = root;
                for (int i = 0; i < path.Count; i++)
                {
                    IFieldSymbol? field = scriptRoot && i == 0
                        ? FindScriptField(current, path[i])
                        : GetSerializableAggregateFields(current)
                            .FirstOrDefault(candidate => candidate.Name == path[i]);
                    if (field == null)
                        return false;
                    fields.Add(field);
                    if (i + 1 < path.Count)
                    {
                        if (field.Type is not INamedTypeSymbol next)
                            return false;
                        current = next;
                    }
                }
                return fields.Count > 0;
            }

            private static IFieldSymbol? FindScriptField(INamedTypeSymbol script, string name)
            {
                INamedTypeSymbol? current = script;
                while (current != null && current.Name != "AcaciaScript")
                {
                    IFieldSymbol? field = current.GetMembers(name).OfType<IFieldSymbol>().FirstOrDefault();
                    if (field != null)
                        return field;
                    current = current.BaseType;
                }
                return null;
            }

            private static bool IsValidTypeName(string name)
            {
                return !name.StartsWith("global::", StringComparison.Ordinal) &&
                    name.Split('.').All(IsValidIdentifierSegment);
            }

            private static bool IsValidIdentifierSegment(string name)
            {
                if (name.Length == 0 || name.Contains('.'))
                    return false;
                return SyntaxFacts.IsValidIdentifier(name) ||
                    SyntaxFacts.GetKeywordKind(name) != SyntaxKind.None ||
                    SyntaxFacts.GetContextualKeywordKind(name) != SyntaxKind.None;
            }

            private static Location AttributeLocation(AttributeData attribute, ISymbol symbol)
            {
                return attribute.ApplicationSyntaxReference?.GetSyntax().GetLocation() ??
                    SymbolLocation(symbol);
            }

            private static Location SymbolLocation(ISymbol symbol)
            {
                return symbol.Locations.FirstOrDefault(location => location.IsInSource) ?? Location.None;
            }

            private void Report(string owner, string message, Location location)
            {
                string key = owner + "\u001f" + message;
                if (_reported.Add(key))
                    Violations.Add(new RenamedFromViolation(owner, message, location));
            }
        }

        private static readonly Dictionary<string, string> SerializablePrimitiveCategories = new Dictionary<string, string>
        {
            { "System.Int32", "int" },
            { "System.Single", "float" },
            { "System.Double", "double" },
            { "System.Boolean", "bool" },
            { "System.Int64", "long" },
            { "System.Byte", "byte" },
            { "System.SByte", "sbyte" },
            { "System.Char", "char" },
            { "System.Int16", "short" },
            { "System.UInt16", "ushort" },
            { "System.UInt32", "uint" },
            { "System.UInt64", "ulong" },
            { "System.String", "string" },
        };

        private static readonly Dictionary<string, string> SerializableMathCategories = new Dictionary<string, string>
        {
            { "System.Numerics.Vector2", "Vector2" },
            { "System.Numerics.Vector3", "Vector3" },
            { "System.Numerics.Vector4", "Vector4" },
            { "System.Numerics.Quaternion", "Quaternion" },
            { "System.Numerics.Matrix4x4", "Matrix4x4" },
        };

        private static readonly Dictionary<string, string> SerializableEngineCategories = new Dictionary<string, string>
        {
            { "Acacia.Engine.Color", "Color" },
            { "Acacia.Engine.Color32", "Color32" },
            { "Acacia.Engine.Rect", "Rect" },
            { "Acacia.Engine.RangeInt", "RangeInt" },
        };

        /// <summary>
        /// Collects ALL serializable fields for NativeAOT hot-reload serialization.
        /// </summary>
        private static List<SerializableFieldInfo> CollectSerializableFields(INamedTypeSymbol symbol, Compilation compilation)
        {
            List<SerializableFieldInfo> fields = new List<SerializableFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != "AcaciaScript")
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (field.IsReadOnly)
                        continue;

                    // Skip fields already seen in a derived class (handles `new` hiding)
                    if (!seenNames.Add(field.Name))
                        continue;

                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");

                    // Inherited non-public serialized fields must be protected so generated partial
                    // accessors on the derived script can reach them.
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else
                    {
                        if (!isPublic && !hasSerializeField)
                            continue;
                    }

                    string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                        .Replace("global::", string.Empty);

                    SerializableFieldInfo? info = ClassifySerializableField(
                        field.Name,
                        codeTypeName,
                        fullTypeName,
                        field.Type,
                        useAccessor: RequiresFieldAccessor(field));
                    if (info != null)
                    {
                        bool hasAggregateContract = IsSerializableAggregateType(field.Type) ||
                            GetCollectionAggregateRoles(field.Type).Count > 0;
                        bool isAggregateNativeBacked = field.Type is INamedTypeSymbol aggregateType &&
                            IsSerializableAggregateType(field.Type) &&
                            TryAnalyzeAggregateType(
                                aggregateType,
                                collectionRole: false,
                                field.Name,
                                out _,
                                out _);
                        info.SetNativeBacked(
                            IsFixedNativeField(field) || IsNativeBackedDynamicField(info) ||
                                isAggregateNativeBacked || hasAggregateContract);
                        FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);
                        info.SetDefaultValue(
                            fieldDefault.HasInitializer,
                            fieldDefault.DefaultValueJson,
                            fieldDefault.DescriptorDefaultValueJson);
                        List<FieldAttributeData> fieldAttrs = CollectFieldAttributes(field);
                        if (fieldAttrs.Count > 0)
                        {
                            info.Attributes.AddRange(fieldAttrs);
                        }
                        fields.Add(info);
                    }
                }
                current = current.BaseType;
            }
            return fields;
        }

        private static bool IsInheritedFieldAccessible(IFieldSymbol field)
        {
            switch (field.DeclaredAccessibility)
            {
                case Accessibility.Protected:
                case Accessibility.ProtectedOrInternal:
                    return true;
                default:
                    return false;
            }
        }

        /// <summary>
        /// Known property attribute names mapped to their kind string and constructor parameter names.
        /// The parameter names must match the order of constructor arguments in the attribute definition.
        /// </summary>
        private static readonly Dictionary<string, (string Kind, string[] ParamNames)> KnownPropertyAttributes =
            new Dictionary<string, (string Kind, string[] ParamNames)>
            {
                { "RangeAttribute", ("Range", new[] { "min", "max" }) },
                { "MinAttribute", ("Min", new[] { "value" }) },
                { "MaxAttribute", ("Max", new[] { "value" }) },
                { "DelayedAttribute", ("Delayed", Array.Empty<string>()) },
                { "HeaderAttribute", ("Header", new[] { "text" }) },
                { "SpaceAttribute", ("Space", new[] { "height" }) },
                { "TooltipAttribute", ("Tooltip", new[] { "text" }) },
                { "InspectorNameAttribute", ("InspectorName", new[] { "displayName" }) },
                { "InspectorOrderAttribute", ("InspectorOrder", new[] { "order" }) },
                { "TextAreaAttribute", ("TextArea", new[] { "minLines", "maxLines" }) },
                { "ColorUsageAttribute", ("ColorUsage", new[] { "showAlpha", "hdr" }) },
                { "AssetReferenceAttribute", ("AssetReference", new[] { "assetType" }) },
                { "ShowIfAttribute", ("ShowIf", new[] { "conditionField" }) },
                { "ReadOnlyAttribute", ("ReadOnly", Array.Empty<string>()) },
            };

        /// <summary>
        /// Collects property attribute metadata from a field symbol by matching against known
        /// inspector attribute names and extracting constructor argument values.
        /// </summary>
        private static List<FieldAttributeData> CollectFieldAttributes(IFieldSymbol field)
        {
            var result = new List<FieldAttributeData>();
            foreach (var attr in field.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (attrName == null)
                    continue;

                if (!KnownPropertyAttributes.TryGetValue(attrName, out var info))
                    continue;

                var parameters = new Dictionary<string, string>();
                for (int i = 0; i < attr.ConstructorArguments.Length && i < info.ParamNames.Length; i++)
                {
                    string paramName = info.ParamNames[i];
                    TypedConstant arg = attr.ConstructorArguments[i];
                    string? literal = TypedConstantToLiteral(arg);
                    if (literal != null)
                    {
                        parameters[paramName] = literal;
                    }
                }

                result.Add(new FieldAttributeData(info.Kind, parameters));
            }
            return result;
        }

        /// <summary>
        /// Converts a Roslyn TypedConstant to a C# literal string suitable for source generation.
        /// </summary>
        private static string? TypedConstantToLiteral(TypedConstant constant)
        {
            if (constant.Kind == TypedConstantKind.Error)
                return null;

            if (constant.IsNull)
                return "null";

            if (constant.Kind == TypedConstantKind.Type)
            {
                // Type argument: emit typeof(...) as a string
                if (constant.Value is INamedTypeSymbol typeSymbol)
                {
                    string typeName = typeSymbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Replace("global::", string.Empty);
                    return $"\"{typeName}\"";
                }
                return "null";
            }

            switch (constant.Value)
            {
                case float f:
                    return $"{f}f";
                case double d:
                    return $"{d}d";
                case int i:
                    return i.ToString();
                case long l:
                    return $"{l}L";
                case bool b:
                    return b ? "true" : "false";
                case string s:
                    return $"\"{EscapeStringLiteral(s)}\"";
                case byte by:
                    return $"(byte){by}";
                case char c:
                    return $"'{EscapeCharLiteral(c)}'";
                default:
                    return constant.Value?.ToString();
            }
        }

        private static string EscapeStringLiteral(string s)
        {
            return s.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\n", "\\n").Replace("\r", "\\r").Replace("\t", "\\t");
        }

        private static string EscapeCharLiteral(char c)
        {
            switch (c)
            {
                case '\\': return "\\\\";
                case '\'': return "\\'";
                case '\n': return "\\n";
                case '\r': return "\\r";
                case '\t': return "\\t";
                default: return c.ToString();
            }
        }

        private static SerializableFieldInfo? ClassifySerializableField(
            string fieldName,
            string codeTypeName,
            string fullTypeName,
            ITypeSymbol typeSymbol,
            int depth = 0,
            bool useAccessor = false)
        {
            if (TryGetAssetRefType(typeSymbol, out string? assetTypeName, out string? assetTypeDisplayName))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "assetRef",
                    assetTypeName: assetTypeName,
                    assetTypeDisplayName: assetTypeDisplayName,
                    useAccessor: useAccessor);
            }

            // Primitives + string
            if (SerializablePrimitiveCategories.TryGetValue(fullTypeName, out string? primCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, primCategory, useAccessor: useAccessor);
            }

            // Math types
            if (SerializableMathCategories.TryGetValue(fullTypeName, out string? mathCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, mathCategory, useAccessor: useAccessor);
            }

            // Engine types
            if (SerializableEngineCategories.TryGetValue(fullTypeName, out string? engineCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, engineCategory, useAccessor: useAccessor);
            }

            // Enum
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                string? underlyingName = underlying?.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                List<string> enumVariants = GetEnumVariantsForSymbol(enumType);
                return new SerializableFieldInfo(fieldName, codeTypeName, "enum",
                    enumUnderlyingType: underlyingName,
                    enumVariants: enumVariants,
                    useAccessor: useAccessor);
            }

            // Array (1D only). Element types may be scalars/strings, [Serializable]
            // aggregates, or the three world/asset reference kinds (AssetRef<T>,
            // Node, Component) — each stored as a 16-byte UUID element like a fixed
            // ref field. The ref categories are gated here (not through the shared
            // IsSerializableElementType, which also gates dictionary key/value types
            // where refs remain unsupported).
            if (typeSymbol is IArrayTypeSymbol arrayType && arrayType.Rank == 1)
            {
                string elemCode = arrayType.ElementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = arrayType.ElementType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? refCat = ClassifyRefElementCategory(arrayType.ElementType);
                if (refCat != null || IsSerializableElementType(elemFull, arrayType.ElementType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, arrayType.ElementType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && arrayType.ElementType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(arrayType.ElementType);
                    List<SerializableFieldInfo>? elemSub = refCat != null
                        ? null
                        : DiscoverElementSubFieldsIfSerializable(arrayType.ElementType, depth);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "array",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(arrayType.ElementType),
                        elementSubFields: elemSub,
                        useAccessor: useAccessor);
                }
            }

            // List<T>
            if (typeSymbol is INamedTypeSymbol namedType1 &&
                namedType1.IsGenericType &&
                namedType1.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.List<T>" &&
                namedType1.TypeArguments.Length == 1)
            {
                var elemType = namedType1.TypeArguments[0];
                string elemCode = elemType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = elemType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? refCat = ClassifyRefElementCategory(elemType);
                if (refCat != null || IsSerializableElementType(elemFull, elemType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, elemType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && elemType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(elemType);
                    List<SerializableFieldInfo>? elemSub = refCat != null
                        ? null
                        : DiscoverElementSubFieldsIfSerializable(elemType, depth);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "list",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(elemType),
                        elementSubFields: elemSub,
                        useAccessor: useAccessor);
                }
            }

            // HashSet<T>. The native collection uses the platform's default scalar
            // equality (ordinal for strings), so only scalar/string/enum and UUID
            // reference elements are accepted.
            if (typeSymbol is INamedTypeSymbol hashSetType &&
                hashSetType.IsGenericType &&
                hashSetType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.HashSet<T>" &&
                hashSetType.TypeArguments.Length == 1)
            {
                ITypeSymbol elementType = hashSetType.TypeArguments[0];
                string elementCode = elementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elementFull = elementType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? referenceCategory = ClassifyRefElementCategory(elementType);
                string? elementCategory = referenceCategory ?? ClassifyElementType(elementFull, elementType);
                if (IsSupportedDynamicScalarCategory(elementCategory) ||
                    IsRefElementCategory(elementCategory) ||
                    IsSerializableStructType(elementType))
                {
                    string? componentTypeDescriptorKey =
                        elementCategory == "componentRef" && elementType is INamedTypeSymbol hashSetComponentType
                            ? DescriptorKeyForComponentType(hashSetComponentType)
                            : null;
                    return new SerializableFieldInfo(
                        fieldName,
                        codeTypeName,
                        "hashSet",
                        elementTypeName: elementCode,
                        elementCategory: elementCategory,
                        elementEnumUnderlyingType: GetEnumUnderlyingTypeForSymbol(elementType),
                        elementEnumVariants: GetEnumVariantsForSymbol(elementType),
                        elementSubFields: DiscoverElementSubFieldsIfSerializable(elementType, depth),
                        elementComponentTypeDescriptorKey: componentTypeDescriptorKey,
                        useAccessor: useAccessor);
                }
            }

            // Dictionary<K,V>
            if (typeSymbol is INamedTypeSymbol namedType2 &&
                namedType2.IsGenericType &&
                namedType2.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.Dictionary<TKey, TValue>" &&
                namedType2.TypeArguments.Length == 2)
            {
                var keyType = namedType2.TypeArguments[0];
                var valType = namedType2.TypeArguments[1];
                string keyCode = keyType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string valCode = valType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string keyFull = keyType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                string valFull = valType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                string? keyCat = ClassifyElementType(keyFull, keyType);
                string? valueReferenceCategory = ClassifyRefElementCategory(valType);
                string? valCat = valueReferenceCategory ?? ClassifyElementType(valFull, valType);
                if ((IsSupportedDynamicScalarCategory(keyCat) || IsSerializableStructType(keyType)) &&
                    (IsSupportedDynamicScalarCategory(valCat) || IsRefElementCategory(valCat) ||
                        IsSerializableStructType(valType)))
                {
                    string? keyEnumUnderlying = GetEnumUnderlyingTypeForSymbol(keyType);
                    string? valEnumUnderlying = GetEnumUnderlyingTypeForSymbol(valType);
                    string? valueComponentTypeDescriptorKey =
                        valCat == "componentRef" && valType is INamedTypeSymbol valueComponentType
                            ? DescriptorKeyForComponentType(valueComponentType)
                            : null;
                    return new SerializableFieldInfo(fieldName, codeTypeName, "dictionary",
                        keyTypeName: keyCode, keyCategory: keyCat,
                        valueTypeName: valCode, valueCategory: valCat,
                        keyEnumUnderlyingType: keyEnumUnderlying,
                        valueEnumUnderlyingType: valEnumUnderlying,
                        keyEnumVariants: GetEnumVariantsForSymbol(keyType),
                        valueEnumVariants: GetEnumVariantsForSymbol(valType),
                        keySubFields: DiscoverElementSubFieldsIfSerializable(keyType, depth),
                        valueSubFields: DiscoverElementSubFieldsIfSerializable(valType, depth),
                        valueComponentTypeDescriptorKey: valueComponentTypeDescriptorKey,
                        useAccessor: useAccessor);
                }
            }

            // World reference: a live Node. Serialized as the node's NodeId Guid and
            // eager-resolved through World.TryGetNode on read.
            if (IsNodeType(typeSymbol))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "nodeRef", useAccessor: useAccessor);
            }

            // World reference: a component on a node. Serialized as the OWNING node's
            // NodeId Guid and resolved via World.TryGetNode + node.TryGet<T> on read.
            if (typeSymbol is INamedTypeSymbol componentType && InheritsFrom(componentType, "Component"))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "componentRef",
                    componentTypeDescriptorKey: DescriptorKeyForComponentType(componentType),
                    useAccessor: useAccessor);
            }

            // AcaciaData subclass. Kept as a distinct category so the existing data-asset
            // handling (and its tests) is unchanged; serialized as the AssetId Guid.
            if (typeSymbol is INamedTypeSymbol namedType3 && InheritsFrom(namedType3, "AcaciaData"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "data", useAccessor: useAccessor);
            }

            // Library reference: any other bare Asset subclass (NodeAsset, etc.).
            // Serialized as the AssetId Guid and resolved via Assets.TryGetLoaded on read.
            if (typeSymbol is INamedTypeSymbol assetType && InheritsFrom(assetType, "Asset"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "assetRefBare", useAccessor: useAccessor);
            }

            // [Serializable] class/struct
            if (depth < 16 && (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct))
            {
                foreach (var attr in typeSymbol.GetAttributes())
                {
                    string? attrName = attr.AttributeClass?.Name;
                    if (attrName == "SerializableAttribute" || attrName == "Serializable")
                    {
                        List<SerializableFieldInfo>? subFields = null;
                        if (typeSymbol is INamedTypeSymbol serNamedType)
                        {
                            subFields = DiscoverSerializableSubFields(serNamedType, depth + 1);
                        }
                        return new SerializableFieldInfo(fieldName, codeTypeName, "serializable",
                            subFields: subFields,
                            useAccessor: useAccessor);
                    }
                }
            }

            // Not serializable
            return null;
        }

        private static List<SerializableFieldInfo>? DiscoverElementSubFieldsIfSerializable(ITypeSymbol typeSymbol, int depth)
        {
            if (depth >= 16) return null;
            if (typeSymbol is not INamedTypeSymbol namedType) return null;
            if (typeSymbol.TypeKind != TypeKind.Struct) return null;
            string? cat = ClassifyElementType(
                typeSymbol.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty),
                typeSymbol);
            if (cat != "serializable") return null;
            if (!TryAnalyzeAggregateType(
                namedType,
                collectionRole: true,
                namedType.Name,
                out _,
                out _))
            {
                return null;
            }
            return DiscoverSerializableSubFields(namedType, depth + 1);
        }

        private static List<SerializableFieldInfo> DiscoverSerializableSubFields(INamedTypeSymbol typeSymbol, int depth)
        {
            var result = new List<SerializableFieldInfo>();
            var seenNames = new HashSet<string>();
            INamedTypeSymbol? cur = typeSymbol;
            while (cur != null && cur.SpecialType != SpecialType.System_Object)
            {
                foreach (ISymbol member in cur.GetMembers())
                {
                    if (member is not IFieldSymbol field) continue;
                    if (field.IsStatic || field.IsConst || field.IsReadOnly) continue;
                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized")) continue;
                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
                    if (!isPublic && !hasSerializeField) continue;
                    if (!seenNames.Add(field.Name)) continue;

                    string nestedCodeType = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string nestedFullType = field.Type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                    SerializableFieldInfo? nestedInfo = ClassifySerializableField(
                        field.Name,
                        nestedCodeType,
                        nestedFullType,
                        field.Type,
                        depth,
                        useAccessor: RequiresFieldAccessor(field));
                    if (nestedInfo != null)
                        result.Add(nestedInfo);
                }
                cur = cur.BaseType;
            }
            return result;
        }

        private static string? ClassifyElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializablePrimitiveCategories.TryGetValue(fullTypeName, out string? primCat))
                return primCat;
            if (SerializableMathCategories.TryGetValue(fullTypeName, out string? mathCat))
                return mathCat;
            if (SerializableEngineCategories.TryGetValue(fullTypeName, out string? engCat))
                return engCat;
            if (typeSymbol.TypeKind == TypeKind.Enum)
                return "enum";
            if (typeSymbol is INamedTypeSymbol nt && InheritsFrom(nt, "AcaciaData"))
                return "data";
            if (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct)
            {
                foreach (var attr in typeSymbol.GetAttributes())
                {
                    string? attrName = attr.AttributeClass?.Name;
                    if (attrName == "SerializableAttribute" || attrName == "Serializable")
                        return "serializable";
                }
            }
            return null;
        }

        /// <summary>
        /// Classify a collection element type as one of the three world/asset
        /// reference kinds, or <c>null</c> when it is not a reference. Mirrors the
        /// fixed-field ref classification: <c>AssetRef&lt;T&gt;</c> → <c>assetRef</c>
        /// (element tag 17), the engine <c>Node</c> → <c>nodeRef</c>, and any
        /// <c>Component</c> subclass → <c>componentRef</c> (both element tag 18). The
        /// weaver re-derives node-vs-component from Cecil, so both map to tag 18 here.
        /// </summary>
        private static string? ClassifyRefElementCategory(ITypeSymbol typeSymbol)
        {
            if (TryGetAssetRefType(typeSymbol, out _, out _))
                return "assetRef";
            if (IsNodeType(typeSymbol))
                return "nodeRef";
            if (typeSymbol is INamedTypeSymbol named && InheritsFrom(named, "Component"))
                return "componentRef";
            return null;
        }

        private static string DescriptorKeyForComponentType(INamedTypeSymbol componentType)
        {
            if (InheritsFrom(componentType, BehaviourName))
            {
                string fullName = componentType
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                return ScriptDescriptorKey(fullName);
            }

            return DefaultDescriptorKeyForComponent(componentType.Name);
        }

        /// <summary>
        /// True for the collection element categories that store a 16-byte UUID per
        /// element (a woven reference element): <c>assetRef</c>, <c>nodeRef</c>,
        /// <c>componentRef</c>.
        /// </summary>
        private static bool IsRefElementCategory(string? category)
        {
            switch (category)
            {
                case "assetRef":
                case "nodeRef":
                case "componentRef":
                    return true;
                default:
                    return false;
            }
        }

        private static string? GetEnumUnderlyingTypeForSymbol(ITypeSymbol typeSymbol)
        {
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                return underlying?.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
            }
            return null;
        }

        private static List<string> GetEnumVariantsForSymbol(ITypeSymbol typeSymbol)
        {
            if (typeSymbol.TypeKind != TypeKind.Enum || typeSymbol is not INamedTypeSymbol enumType)
                return new List<string>();

            return enumType
                .GetMembers()
                .OfType<IFieldSymbol>()
                .Where(member => member.HasConstantValue)
                .Select(member => member.Name)
                .ToList();
        }

        private static bool IsSerializableElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializablePrimitiveCategories.ContainsKey(fullTypeName)) return true;
            if (SerializableMathCategories.ContainsKey(fullTypeName)) return true;
            if (SerializableEngineCategories.ContainsKey(fullTypeName)) return true;
            if (typeSymbol.TypeKind == TypeKind.Enum) return true;
            if (typeSymbol is INamedTypeSymbol nt && InheritsFrom(nt, "AcaciaData")) return true;
            if (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct)
            {
                foreach (var attr in typeSymbol.GetAttributes())
                {
                    string? attrName = attr.AttributeClass?.Name;
                    if (attrName == "SerializableAttribute" || attrName == "Serializable")
                        return true;
                }
            }
            return false;
        }

        private static bool IsSerializableStructType(ITypeSymbol typeSymbol)
        {
            return typeSymbol.TypeKind == TypeKind.Struct && HasSerializableAttribute(typeSymbol);
        }

        private static bool HasSerializableAttribute(ITypeSymbol typeSymbol)
        {
            foreach (AttributeData attr in typeSymbol.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (attrName == "SerializableAttribute" || attrName == "Serializable")
                    return true;
            }
            return false;
        }

        /// <summary>
        /// True when the type is the engine's <c>Acacia.Engine.Node</c> world-reference type.
        /// </summary>
        private static bool IsNodeType(ITypeSymbol typeSymbol)
        {
            return typeSymbol is INamedTypeSymbol named &&
                named.Name == "Node" &&
                named.ContainingNamespace?.ToDisplayString() == "Acacia.Engine";
        }

        private static bool IsFixedNativeField(IFieldSymbol field)
        {
            if (TryGetAssetRefType(field.Type, out _, out _))
                return true;

            // Node/component world references occupy a fixed 16-byte UUID slot.
            if (IsNodeType(field.Type))
                return true;
            if (field.Type is INamedTypeSymbol componentType &&
                InheritsFrom(componentType, "Component"))
                return true;

            if (field.Type.TypeKind == TypeKind.Enum)
                return true;

            string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            return SupportedFixedNativeTypes.ContainsKey(fullTypeName);
        }

        private static FieldDefaultInfo GetFieldDefaultInfo(IFieldSymbol field, Compilation compilation)
        {
            string csharpDefault = GetCSharpDefaultValueJson(field.Type);
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax.DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }

                if (declarator?.Initializer == null)
                    continue;

                SemanticModel semanticModel = compilation.GetSemanticModel(declarator.SyntaxTree);
                IOperation? operation = semanticModel.GetOperation(declarator.Initializer.Value);
                if (operation != null &&
                    TrySerializeDefaultOperation(operation, field.Type, out string initializerJson))
                {
                    string? descriptorDefault = TrySerializeDescriptorDefaultOperation(
                        operation, field.Type, out string descriptorJson)
                        ? descriptorJson
                        : null;
                    return new FieldDefaultInfo(true, initializerJson, descriptorDefault);
                }

                // Keep hasInitializer=false for an initializer outside the deterministic
                // surface. The IL weaver treats a constructor store with this policy as
                // a hard error, preventing it from silently dropping a value the
                // generator could not faithfully encode.
                return new FieldDefaultInfo(false, csharpDefault, null);
            }

            string? zeroDescriptorDefault = TrySerializeDescriptorZero(
                field.Type, out string zeroDescriptorJson)
                ? zeroDescriptorJson
                : null;
            return new FieldDefaultInfo(false, csharpDefault, zeroDescriptorDefault);
        }

        private static IReadOnlyDictionary<string, FieldDefaultInfo> GetAggregateLeafDefaults(
            IFieldSymbol rootField,
            List<AggregateLeafInfo> leaves,
            Compilation compilation)
        {
            if (TryGetAggregateLeafDefaults(
                rootField,
                leaves,
                compilation,
                out Dictionary<string, FieldDefaultInfo> defaults,
                out _))
            {
                return defaults;
            }

            var fallback = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            foreach (AggregateLeafInfo leaf in leaves)
            {
                string defaultJson = GetCSharpDefaultValueJson(leaf.Field.Type);
                string? descriptorJson = TrySerializeDescriptorZero(
                    leaf.Field.Type,
                    out string descriptorZero)
                    ? descriptorZero
                    : null;
                fallback[string.Join(".", leaf.RelativePath)] =
                    new FieldDefaultInfo(false, defaultJson, descriptorJson);
            }
            return fallback;
        }

        private static bool TryGetAggregateLeafDefaults(
            IFieldSymbol rootField,
            List<AggregateLeafInfo> leaves,
            Compilation compilation,
            out Dictionary<string, FieldDefaultInfo> defaults,
            out string error)
        {
            defaults = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            IOperation? rootOperation = TryGetFieldInitializerOperation(
                rootField,
                compilation,
                out IOperation? initializer)
                ? initializer
                : null;
            bool rootHasInitializer = rootOperation != null;

            if (rootField.Type is not INamedTypeSymbol rootType)
            {
                error = $"aggregate field '{rootField.Name}' does not resolve to a named type";
                return false;
            }

            var leafLookup = leaves.ToDictionary(
                leaf => string.Join(".", leaf.RelativePath),
                leaf => leaf,
                StringComparer.Ordinal);
            return TryEvaluateAggregateDefaults(
                rootType,
                rootOperation,
                rootType.TypeKind == TypeKind.Class,
                rootHasInitializer,
                rootField.Name,
                new List<string>(),
                leafLookup,
                compilation,
                defaults,
                out error);
        }

        private static bool TryEvaluateAggregateDefaults(
            INamedTypeSymbol type,
            IOperation? valueOperation,
            bool constructWhenMissing,
            bool inheritedInitializer,
            string rootPath,
            List<string> path,
            IReadOnlyDictionary<string, AggregateLeafInfo> leaves,
            Compilation compilation,
            Dictionary<string, FieldDefaultInfo> defaults,
            out string error)
        {
            valueOperation = valueOperation == null ? null : UnwrapDefaultOperation(valueOperation);
            IObjectCreationOperation? creation = valueOperation as IObjectCreationOperation;
            bool isNullOrDefault = valueOperation is IDefaultValueOperation ||
                (valueOperation?.ConstantValue.HasValue == true &&
                    valueOperation.ConstantValue.Value == null);
            bool constructed = creation != null ||
                (valueOperation == null && constructWhenMissing) ||
                (isNullOrDefault && type.TypeKind == TypeKind.Class);

            if (creation != null &&
                !SymbolEqualityComparer.Default.Equals(creation.Type, type))
            {
                string currentPath = path.Count == 0
                    ? rootPath
                    : rootPath + "." + string.Join(".", path);
                string declaredType = type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string constructedType = creation.Type?.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) ?? "<unknown>";
                error = $"aggregate initializer at '{currentPath}' constructs runtime type " +
                    $"'{constructedType}', but by-value aggregates require the exact declared type " +
                    $"'{declaredType}'";
                return false;
            }

            if (creation != null && creation.Arguments.Length != 0)
            {
                string currentPath = path.Count == 0
                    ? rootPath
                    : rootPath + "." + string.Join(".", path);
                error = $"aggregate initializer at '{currentPath}' calls a non-parameterless constructor";
                return false;
            }
            if (valueOperation != null && creation == null && !isNullOrDefault)
            {
                string currentPath = path.Count == 0
                    ? rootPath
                    : rootPath + "." + string.Join(".", path);
                error = $"aggregate initializer at '{currentPath}' is not a default or object creation expression";
                return false;
            }

            if (!TryGetAggregateObjectInitializerAssignments(
                creation,
                out IReadOnlyDictionary<IFieldSymbol, IOperation> assignments))
            {
                string currentPath = path.Count == 0
                    ? rootPath
                    : rootPath + "." + string.Join(".", path);
                error = $"aggregate initializer at '{currentPath}' contains a property, member, or collection initializer";
                return false;
            }
            foreach (IFieldSymbol field in GetSerializableAggregateFields(type))
            {
                path.Add(field.Name);
                string relativePath = string.Join(".", path);
                string fullPath = rootPath + "." + relativePath;
                IOperation? memberOperation = null;
                bool memberHasInitializer = inheritedInitializer;
                if (assignments.TryGetValue(field, out IOperation? assigned))
                {
                    memberOperation = assigned;
                    memberHasInitializer = true;
                }
                else if (constructed &&
                    TryGetFieldInitializerOperation(field, compilation, out IOperation? declaredInitializer))
                {
                    memberOperation = declaredInitializer;
                    memberHasInitializer = true;
                }

                if (IsSerializableAggregateType(field.Type) && field.Type is INamedTypeSymbol nestedType)
                {
                    bool nestedConstructWhenMissing = nestedType.TypeKind == TypeKind.Class;
                    if (!TryEvaluateAggregateDefaults(
                        nestedType,
                        memberOperation,
                        nestedConstructWhenMissing,
                        memberHasInitializer,
                        rootPath,
                        path,
                        leaves,
                        compilation,
                        defaults,
                        out error))
                    {
                        path.RemoveAt(path.Count - 1);
                        return false;
                    }
                    path.RemoveAt(path.Count - 1);
                    continue;
                }

                if (!leaves.TryGetValue(relativePath, out AggregateLeafInfo? leaf))
                {
                    error = $"aggregate default path '{fullPath}' is not present in the analyzed layout";
                    path.RemoveAt(path.Count - 1);
                    return false;
                }

                string defaultJson;
                string? descriptorJson;
                if (memberOperation != null)
                {
                    if (!TrySerializeDefaultOperation(memberOperation, field.Type, out defaultJson))
                    {
                        error = $"aggregate initializer at '{fullPath}' cannot be represented in native defaults";
                        path.RemoveAt(path.Count - 1);
                        return false;
                    }
                    descriptorJson = TrySerializeDescriptorDefaultOperation(
                        memberOperation,
                        field.Type,
                        out string serializedDescriptor)
                        ? serializedDescriptor
                        : null;
                }
                else
                {
                    defaultJson = GetCSharpDefaultValueJson(field.Type);
                    descriptorJson = TrySerializeDescriptorZero(
                        field.Type,
                        out string descriptorZero)
                        ? descriptorZero
                        : null;
                }

                defaults[relativePath] = new FieldDefaultInfo(
                    memberHasInitializer,
                    defaultJson,
                    descriptorJson);
                path.RemoveAt(path.Count - 1);
            }

            error = string.Empty;
            return true;
        }

        private static bool TryGetAggregateObjectInitializerAssignments(
            IObjectCreationOperation? creation,
            out IReadOnlyDictionary<IFieldSymbol, IOperation> assignments)
        {
            var collected = new Dictionary<IFieldSymbol, IOperation>(SymbolEqualityComparer.Default);
            if (creation?.Initializer == null)
            {
                assignments = collected;
                return true;
            }

            foreach (IOperation initializer in creation.Initializer.Initializers)
            {
                if (initializer is not ISimpleAssignmentOperation assignment ||
                    UnwrapDefaultOperation(assignment.Target) is not IFieldReferenceOperation fieldReference)
                {
                    assignments = collected;
                    return false;
                }
                collected[fieldReference.Field] = assignment.Value;
            }
            assignments = collected;
            return true;
        }

        private static bool TryGetFieldInitializerOperation(
            IFieldSymbol field,
            Compilation compilation,
            out IOperation? operation)
        {
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax.DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }
                if (declarator?.Initializer == null)
                    continue;
                operation = compilation.GetSemanticModel(declarator.SyntaxTree)
                    .GetOperation(declarator.Initializer.Value);
                return operation != null;
            }
            operation = null;
            return false;
        }

        private static string GetCSharpDefaultValueJson(ITypeSymbol type)
        {
            if (type.IsReferenceType || type is IArrayTypeSymbol)
                return "null";

            if (type is INamedTypeSymbol nullableType &&
                nullableType.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T)
            {
                return "null";
            }

            if (type.TypeKind == TypeKind.Enum)
                return "0";

            switch (type.SpecialType)
            {
                case SpecialType.System_Boolean:
                    return "false";
                case SpecialType.System_Char:
                case SpecialType.System_SByte:
                case SpecialType.System_Byte:
                case SpecialType.System_Int16:
                case SpecialType.System_UInt16:
                case SpecialType.System_Int32:
                case SpecialType.System_UInt32:
                case SpecialType.System_Int64:
                case SpecialType.System_UInt64:
                    return "0";
                case SpecialType.System_Single:
                case SpecialType.System_Double:
                    return "0.0";
            }

            string fullTypeName = type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            switch (fullTypeName)
            {
                case "System.Numerics.Vector2":
                    return "[0.0,0.0]";
                case "System.Numerics.Vector3":
                    return "[0.0,0.0,0.0]";
                case "System.Numerics.Vector4":
                case "System.Numerics.Quaternion":
                case "Acacia.Engine.Color":
                case "Acacia.Engine.Color32":
                    return "[0.0,0.0,0.0,0.0]";
                default:
                    return "null";
            }
        }

        private static bool TrySerializeDefaultOperation(
            IOperation operation,
            ITypeSymbol targetType,
            out string json)
        {
            operation = UnwrapDefaultOperation(operation);

            if (operation is IDefaultValueOperation)
            {
                if (IsSerializableStructType(targetType))
                    return TrySerializeAggregateZero(targetType, descriptorValues: false, out json);
                json = GetCSharpDefaultValueJson(targetType);
                return true;
            }

            if (operation.ConstantValue.HasValue &&
                TrySerializeConstant(operation.ConstantValue.Value, targetType, out json))
            {
                return true;
            }

            if (targetType.SpecialType == SpecialType.System_String &&
                operation is IFieldReferenceOperation stringField &&
                stringField.Field.IsStatic &&
                stringField.Field.Name == "Empty" &&
                stringField.Field.ContainingType.SpecialType == SpecialType.System_String)
            {
                json = "\"\"";
                return true;
            }

            if (TrySerializeKnownNumericsValue(operation, targetType, out json))
                return true;

            if (IsSerializableStructType(targetType) &&
                TrySerializeAggregateValue(operation, targetType, descriptorValues: false, out json))
            {
                return true;
            }

            if (operation is ICollectionExpressionOperation collectionExpression)
            {
                return TrySerializeCollectionExpression(
                    collectionExpression,
                    targetType,
                    descriptorValues: false,
                    out json);
            }

            if (TryGetAssetRefType(targetType, out _, out _) &&
                operation is IObjectCreationOperation assetRefCreation &&
                assetRefCreation.Arguments.Length == 0)
            {
                json = "null";
                return true;
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                if (operation is IArrayInitializerOperation arrayInitializer)
                    return TrySerializeSequence(
                        arrayInitializer.ElementValues,
                        arrayType.ElementType,
                        out json);

                if (operation is IArrayCreationOperation arrayCreation)
                    return TrySerializeArrayCreation(arrayCreation, arrayType, out json);

                if (operation is IInvocationOperation invocation &&
                    invocation.TargetMethod.Name == "Empty" &&
                    invocation.TargetMethod.ContainingType.SpecialType == SpecialType.System_Array &&
                    invocation.Arguments.Length == 0)
                {
                    json = "[]";
                    return true;
                }
            }

            if (IsListType(targetType, out ITypeSymbol? elementType) &&
                operation is IObjectCreationOperation listCreation)
            {
                return TrySerializeListCreation(listCreation, elementType!, out json);
            }

            if (IsDictionaryType(targetType, out ITypeSymbol? keyType, out ITypeSymbol? valueType) &&
                operation is IObjectCreationOperation dictionaryCreation)
            {
                return TrySerializeDictionaryCreation(
                    dictionaryCreation,
                    keyType!,
                    valueType!,
                    descriptorValues: false,
                    out json);
            }

            if (IsHashSetType(targetType, out ITypeSymbol? setElementType) &&
                operation is IObjectCreationOperation hashSetCreation)
            {
                return TrySerializeHashSetCreation(
                    hashSetCreation,
                    setElementType!,
                    descriptorValues: false,
                    out json);
            }

            json = string.Empty;
            return false;
        }

        private static IOperation UnwrapDefaultOperation(IOperation operation)
        {
            while (true)
            {
                if (operation is IConversionOperation conversion)
                {
                    operation = conversion.Operand;
                    continue;
                }

                if (operation is IParenthesizedOperation parenthesized)
                {
                    operation = parenthesized.Operand;
                    continue;
                }

                return operation;
            }
        }

        private static bool TrySerializeDescriptorDefaultOperation(
            IOperation operation,
            ITypeSymbol targetType,
            out string json)
        {
            operation = UnwrapDefaultOperation(operation);

            if (operation is IDefaultValueOperation)
            {
                if (IsSerializableStructType(targetType))
                    return TrySerializeAggregateZero(targetType, descriptorValues: true, out json);
                return TrySerializeDescriptorZero(targetType, out json);
            }

            if (operation.ConstantValue.HasValue)
                return TrySerializeDescriptorConstant(operation.ConstantValue.Value, targetType, out json);

            if (targetType.SpecialType == SpecialType.System_String &&
                operation is IFieldReferenceOperation stringField &&
                stringField.Field.IsStatic &&
                stringField.Field.Name == "Empty" &&
                stringField.Field.ContainingType.SpecialType == SpecialType.System_String)
            {
                json = "\"\"";
                return true;
            }

            if (TrySerializeKnownNumericsValue(operation, targetType, out json))
                return true;

            if (IsSerializableStructType(targetType) &&
                TrySerializeAggregateValue(operation, targetType, descriptorValues: true, out json))
            {
                return true;
            }

            if (operation is ICollectionExpressionOperation collectionExpression)
            {
                return TrySerializeCollectionExpression(
                    collectionExpression,
                    targetType,
                    descriptorValues: true,
                    out json);
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                if (operation is IArrayInitializerOperation arrayInitializer)
                    return TrySerializeDescriptorSequence(
                        arrayInitializer.ElementValues,
                        arrayType.ElementType,
                        out json);

                if (operation is IArrayCreationOperation arrayCreation)
                    return TrySerializeDescriptorArrayCreation(arrayCreation, arrayType, out json);
                if (operation is IInvocationOperation invocation &&
                    invocation.TargetMethod.Name == "Empty" &&
                    invocation.TargetMethod.ContainingType.SpecialType == SpecialType.System_Array &&
                    invocation.Arguments.Length == 0)
                {
                    json = "[]";
                    return true;
                }
            }

            if (IsListType(targetType, out ITypeSymbol? elementType) &&
                operation is IObjectCreationOperation listCreation)
            {
                return TrySerializeDescriptorListCreation(listCreation, elementType!, out json);
            }

            if (IsDictionaryType(targetType, out ITypeSymbol? keyType, out ITypeSymbol? valueType) &&
                operation is IObjectCreationOperation dictionaryCreation)
            {
                return TrySerializeDictionaryCreation(
                    dictionaryCreation,
                    keyType!,
                    valueType!,
                    descriptorValues: true,
                    out json);
            }

            if (IsHashSetType(targetType, out ITypeSymbol? setElementType) &&
                operation is IObjectCreationOperation hashSetCreation)
            {
                return TrySerializeHashSetCreation(
                    hashSetCreation,
                    setElementType!,
                    descriptorValues: true,
                    out json);
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeAggregateValue(
            IOperation operation,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (targetType is not INamedTypeSymbol aggregateType ||
                operation.SemanticModel?.Compilation is not Compilation compilation ||
                !TryAnalyzeAggregateType(
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _))
            {
                json = string.Empty;
                return false;
            }

            var leafLookup = leaves.ToDictionary(
                leaf => string.Join(".", leaf.RelativePath),
                leaf => leaf,
                StringComparer.Ordinal);
            var defaults = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            if (!TryEvaluateAggregateDefaults(
                aggregateType,
                operation,
                constructWhenMissing: false,
                inheritedInitializer: true,
                aggregateType.Name,
                new List<string>(),
                leafLookup,
                compilation,
                defaults,
                out _))
            {
                json = string.Empty;
                return false;
            }

            var builder = new StringBuilder();
            builder.Append('{');
            for (int i = 0; i < leaves.Count; i++)
            {
                if (i > 0)
                    builder.Append(',');
                string path = string.Join(".", leaves[i].RelativePath);
                builder.Append(JsonString(path));
                builder.Append(':');
                FieldDefaultInfo value = defaults[path];
                string? encoded = descriptorValues
                    ? value.DescriptorDefaultValueJson
                    : value.DefaultValueJson;
                if (encoded == null)
                {
                    json = string.Empty;
                    return false;
                }
                builder.Append(encoded);
            }
            builder.Append('}');
            json = builder.ToString();
            return true;
        }

        private static bool TrySerializeAggregateZero(
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (targetType is not INamedTypeSymbol aggregateType ||
                !TryAnalyzeAggregateType(
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _))
            {
                json = string.Empty;
                return false;
            }

            var builder = new StringBuilder();
            builder.Append('{');
            for (int i = 0; i < leaves.Count; i++)
            {
                if (i > 0)
                    builder.Append(',');
                AggregateLeafInfo leaf = leaves[i];
                builder.Append(JsonString(string.Join(".", leaf.RelativePath)));
                builder.Append(':');
                if (descriptorValues &&
                    TrySerializeDescriptorZero(leaf.Field.Type, out string descriptorZero))
                {
                    builder.Append(descriptorZero);
                }
                else
                {
                    builder.Append(GetCSharpDefaultValueJson(leaf.Field.Type));
                }
            }
            builder.Append('}');
            json = builder.ToString();
            return true;
        }

        private static bool TrySerializeDescriptorConstant(
            object? value,
            ITypeSymbol targetType,
            out string json)
        {
            if (value == null)
            {
                json = string.Empty;
                return false;
            }

            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
            {
                foreach (IFieldSymbol member in enumType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!member.HasConstantValue || member.ConstantValue == null)
                        continue;
                    if (TrySerializeConstant(member.ConstantValue, enumType.EnumUnderlyingType!, out string memberJson) &&
                        TrySerializeConstant(value, enumType.EnumUnderlyingType!, out string valueJson) &&
                        memberJson == valueJson)
                    {
                        json = JsonString(member.Name);
                        return true;
                    }
                }
                json = string.Empty;
                return false;
            }

            if (targetType.SpecialType == SpecialType.System_Char)
            {
                char character = Convert.ToChar(value, CultureInfo.InvariantCulture);
                if (char.IsSurrogate(character))
                {
                    json = string.Empty;
                    return false;
                }
                json = JsonString(character.ToString());
                return true;
            }

            if (targetType.SpecialType == SpecialType.System_UInt64)
            {
                ulong number = Convert.ToUInt64(value, CultureInfo.InvariantCulture);
                json = number > long.MaxValue
                    ? JsonString(number.ToString(CultureInfo.InvariantCulture))
                    : number.ToString(CultureInfo.InvariantCulture);
                return true;
            }

            return TrySerializeConstant(value, targetType, out json);
        }

        private static bool TrySerializeDescriptorZero(ITypeSymbol type, out string json)
        {
            if (IsSerializableStructType(type))
                return TrySerializeAggregateZero(type, descriptorValues: true, out json);
            if (type.IsReferenceType || type is IArrayTypeSymbol)
            {
                json = string.Empty;
                return false;
            }
            if (type.TypeKind == TypeKind.Enum)
                return TrySerializeDescriptorConstant(0, type, out json);
            if (type.SpecialType == SpecialType.System_Char)
            {
                json = JsonString("\0");
                return true;
            }
            json = GetCSharpDefaultValueJson(type);
            return json != "null";
        }

        private static bool TrySerializeDescriptorArrayCreation(
            IArrayCreationOperation creation,
            IArrayTypeSymbol arrayType,
            out string json)
        {
            if (creation.Initializer != null)
                return TrySerializeDescriptorSequence(
                    creation.Initializer.ElementValues, arrayType.ElementType, out json);

            if (creation.DimensionSizes.Length == 1)
            {
                IOperation dimension = UnwrapDefaultOperation(creation.DimensionSizes[0]);
                if (dimension.ConstantValue.HasValue && dimension.ConstantValue.Value != null)
                {
                    int length;
                    try
                    {
                        length = Convert.ToInt32(dimension.ConstantValue.Value, CultureInfo.InvariantCulture);
                    }
                    catch (Exception)
                    {
                        json = string.Empty;
                        return false;
                    }
                    if (length >= 0 && length <= 65536)
                    {
                        if (length == 0)
                        {
                            json = "[]";
                            return true;
                        }
                        if (TrySerializeDescriptorZero(arrayType.ElementType, out string element))
                        {
                            json = "[" + string.Join(",", Enumerable.Repeat(element, length)) + "]";
                            return true;
                        }
                    }
                }
            }
            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDescriptorListCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            out string json)
        {
            if (creation.Initializer != null && creation.Initializer.Initializers.Length > 0)
            {
                var elements = new List<IOperation>();
                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    if (initializer is not IInvocationOperation addCall || addCall.Arguments.Length != 1)
                    {
                        json = string.Empty;
                        return false;
                    }
                    elements.Add(addCall.Arguments[0].Value);
                }
                return TrySerializeDescriptorSequence(elements, elementType, out json);
            }
            if (creation.Arguments.Length == 0 ||
                (creation.Arguments.Length == 1 &&
                 creation.Arguments[0].Parameter?.Type.SpecialType == SpecialType.System_Int32))
            {
                json = "[]";
                return true;
            }
            if (creation.Arguments.Length == 1)
            {
                IOperation source = UnwrapDefaultOperation(creation.Arguments[0].Value);
                if (source is IArrayCreationOperation arrayCreation && arrayCreation.Initializer != null)
                    return TrySerializeDescriptorSequence(
                        arrayCreation.Initializer.ElementValues, elementType, out json);
            }
            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDescriptorSequence(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            out string json)
        {
            var values = new List<string>();
            foreach (IOperation element in elements)
            {
                if (!TrySerializeDescriptorDefaultOperation(element, elementType, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeConstant(object? value, ITypeSymbol targetType, out string json)
        {
            if (value == null)
            {
                json = "null";
                return targetType.IsReferenceType ||
                    targetType is IArrayTypeSymbol ||
                    targetType.NullableAnnotation == NullableAnnotation.Annotated;
            }

            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
            {
                if (enumType.EnumUnderlyingType != null)
                    return TrySerializeConstant(value, enumType.EnumUnderlyingType, out json);
            }

            try
            {
                switch (targetType.SpecialType)
                {
                    case SpecialType.System_String:
                        if (value is string text)
                        {
                            if (!IsWellFormedUtf16(text))
                                break;
                            json = JsonString(text);
                            return true;
                        }
                        break;
                    case SpecialType.System_Boolean:
                        json = Convert.ToBoolean(value, CultureInfo.InvariantCulture) ? "true" : "false";
                        return true;
                    case SpecialType.System_Char:
                        if (value is char character && char.IsSurrogate(character))
                            break;
                        json = Convert.ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_SByte:
                        json = Convert.ToSByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Byte:
                        json = Convert.ToByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int16:
                        json = Convert.ToInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt16:
                        json = Convert.ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int32:
                        json = Convert.ToInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt32:
                        json = Convert.ToUInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int64:
                        json = Convert.ToInt64(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt64:
                        json = Convert.ToUInt64(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Single:
                    {
                        float number = Convert.ToSingle(value, CultureInfo.InvariantCulture);
                        if (float.IsNaN(number) || float.IsInfinity(number))
                            break;
                        json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                        return true;
                    }
                    case SpecialType.System_Double:
                    {
                        double number = Convert.ToDouble(value, CultureInfo.InvariantCulture);
                        if (double.IsNaN(number) || double.IsInfinity(number))
                            break;
                        json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                        return true;
                    }
                }
            }
            catch (Exception)
            {
                // A constant conversion outside the declared field's representable
                // range is not a deterministic supported initializer.
            }

            json = string.Empty;
            return false;
        }

        private static string EnsureJsonFloatingPoint(string value)
        {
            if (value.IndexOf('.') < 0 &&
                value.IndexOf('e') < 0 &&
                value.IndexOf('E') < 0)
            {
                return value + ".0";
            }
            return value;
        }

        private static bool IsWellFormedUtf16(string value)
        {
            for (int i = 0; i < value.Length; i++)
            {
                char character = value[i];
                if (char.IsHighSurrogate(character))
                {
                    if (i + 1 >= value.Length || !char.IsLowSurrogate(value[i + 1]))
                        return false;
                    i++;
                }
                else if (char.IsLowSurrogate(character))
                {
                    return false;
                }
            }
            return true;
        }

        private static bool TrySerializeKnownNumericsValue(
            IOperation operation,
            ITypeSymbol targetType,
            out string json)
        {
            string fullTypeName = targetType.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (fullTypeName != "System.Numerics.Vector2" &&
                fullTypeName != "System.Numerics.Vector3" &&
                fullTypeName != "System.Numerics.Vector4" &&
                fullTypeName != "System.Numerics.Quaternion")
            {
                json = string.Empty;
                return false;
            }

            if (operation is IPropertyReferenceOperation propertyReference &&
                propertyReference.Property.IsStatic &&
                propertyReference.Property.ContainingType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == fullTypeName &&
                TryGetKnownNumericsProperty(fullTypeName, propertyReference.Property.Name, out json))
            {
                return true;
            }

            if (operation is not IObjectCreationOperation creation)
            {
                json = string.Empty;
                return false;
            }

            if (creation.Arguments.Length == 0)
            {
                json = GetCSharpDefaultValueJson(targetType);
                return true;
            }

            var values = new List<string>();
            foreach (IArgumentOperation argument in creation.Arguments)
            {
                string argumentType = argument.Parameter?.Type
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) ?? string.Empty;
                if (argumentType == "System.Numerics.Vector2" ||
                    argumentType == "System.Numerics.Vector3" ||
                    argumentType == "System.Numerics.Vector4")
                {
                    if (!TrySerializeKnownNumericsValue(
                            argument.Value,
                            argument.Parameter!.Type,
                            out string nestedJson) ||
                        !TryGetSerializedVectorComponents(nestedJson, out string[] nestedValues))
                    {
                        json = string.Empty;
                        return false;
                    }
                    values.AddRange(nestedValues);
                    continue;
                }

                if (!TrySerializeFloatingArgument(argument.Value, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }

            int componentCount = fullTypeName == "System.Numerics.Vector2" ? 2 :
                fullTypeName == "System.Numerics.Vector3" ? 3 : 4;
            if (values.Count == 1 && fullTypeName != "System.Numerics.Quaternion")
            {
                while (values.Count < componentCount)
                    values.Add(values[0]);
            }

            if (values.Count != componentCount)
            {
                json = string.Empty;
                return false;
            }

            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TryGetSerializedVectorComponents(
            string serializedValue,
            out string[] components)
        {
            if (serializedValue.Length < 2 ||
                serializedValue[0] != '[' ||
                serializedValue[serializedValue.Length - 1] != ']')
            {
                components = Array.Empty<string>();
                return false;
            }

            components = serializedValue
                .Substring(1, serializedValue.Length - 2)
                .Split(',');
            return components.Length > 0;
        }

        private static bool TryGetKnownNumericsProperty(
            string fullTypeName,
            string propertyName,
            out string json)
        {
            if (fullTypeName == "System.Numerics.Quaternion" && propertyName == "Identity")
            {
                json = "[0.0,0.0,0.0,1.0]";
                return true;
            }

            int componentCount = fullTypeName == "System.Numerics.Vector2" ? 2 :
                fullTypeName == "System.Numerics.Vector3" ? 3 : 4;
            if (propertyName == "Zero")
            {
                json = "[" + string.Join(",", Enumerable.Repeat("0.0", componentCount)) + "]";
                return true;
            }
            if (propertyName == "One")
            {
                json = "[" + string.Join(",", Enumerable.Repeat("1.0", componentCount)) + "]";
                return true;
            }

            int unitIndex;
            switch (propertyName)
            {
                case "UnitX": unitIndex = 0; break;
                case "UnitY": unitIndex = 1; break;
                case "UnitZ": unitIndex = 2; break;
                case "UnitW": unitIndex = 3; break;
                default:
                    json = string.Empty;
                    return false;
            }

            if (unitIndex >= componentCount)
            {
                json = string.Empty;
                return false;
            }

            var components = Enumerable.Repeat("0.0", componentCount).ToArray();
            components[unitIndex] = "1.0";
            json = "[" + string.Join(",", components) + "]";
            return true;
        }

        private static bool TrySerializeFloatingArgument(IOperation operation, out string json)
        {
            operation = UnwrapDefaultOperation(operation);
            if (!operation.ConstantValue.HasValue || operation.ConstantValue.Value == null)
            {
                json = string.Empty;
                return false;
            }

            try
            {
                float number = Convert.ToSingle(operation.ConstantValue.Value, CultureInfo.InvariantCulture);
                if (float.IsNaN(number) || float.IsInfinity(number))
                {
                    json = string.Empty;
                    return false;
                }
                json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                return true;
            }
            catch (Exception)
            {
                json = string.Empty;
                return false;
            }
        }

        private static bool TrySerializeArrayCreation(
            IArrayCreationOperation creation,
            IArrayTypeSymbol arrayType,
            out string json)
        {
            if (creation.Initializer != null)
            {
                return TrySerializeSequence(
                    creation.Initializer.ElementValues,
                    arrayType.ElementType,
                    out json);
            }

            if (creation.DimensionSizes.Length == 1)
            {
                IOperation dimension = UnwrapDefaultOperation(creation.DimensionSizes[0]);
                if (dimension.ConstantValue.HasValue &&
                    dimension.ConstantValue.Value != null)
                {
                    try
                    {
                        int length = Convert.ToInt32(
                            dimension.ConstantValue.Value,
                            CultureInfo.InvariantCulture);
                        if (length >= 0 && length <= 65536)
                        {
                            string elementDefault = IsSerializableStructType(arrayType.ElementType) &&
                                TrySerializeAggregateZero(
                                    arrayType.ElementType,
                                    descriptorValues: false,
                                    out string aggregateDefault)
                                ? aggregateDefault
                                : GetCSharpDefaultValueJson(arrayType.ElementType);
                            json = "[" + string.Join(",", Enumerable.Repeat(elementDefault, length)) + "]";
                            return true;
                        }
                    }
                    catch (Exception)
                    {
                    }
                }
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeListCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            out string json)
        {
            if (creation.Initializer != null && creation.Initializer.Initializers.Length > 0)
            {
                var elements = new List<IOperation>();
                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    if (initializer is not IInvocationOperation addCall ||
                        addCall.Arguments.Length != 1)
                    {
                        json = string.Empty;
                        return false;
                    }
                    elements.Add(addCall.Arguments[0].Value);
                }
                return TrySerializeSequence(elements, elementType, out json);
            }

            if (creation.Arguments.Length == 0 ||
                (creation.Arguments.Length == 1 &&
                    creation.Arguments[0].Parameter?.Type.SpecialType == SpecialType.System_Int32))
            {
                json = "[]";
                return true;
            }

            if (creation.Arguments.Length == 1)
            {
                IOperation source = UnwrapDefaultOperation(creation.Arguments[0].Value);
                if (source is IArrayCreationOperation arrayCreation &&
                    arrayCreation.Initializer != null)
                {
                    return TrySerializeSequence(
                        arrayCreation.Initializer.ElementValues,
                        elementType,
                        out json);
                }
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeSequence(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            out string json)
        {
            var values = new List<string>();
            foreach (IOperation element in elements)
            {
                if (!TrySerializeDefaultOperation(element, elementType, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeCollectionExpression(
            ICollectionExpressionOperation collection,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (collection.Elements.Any(element => element is ISpreadOperation))
            {
                json = string.Empty;
                return false;
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                return descriptorValues
                    ? TrySerializeDescriptorSequence(
                        collection.Elements,
                        arrayType.ElementType,
                        out json)
                    : TrySerializeSequence(
                        collection.Elements,
                        arrayType.ElementType,
                        out json);
            }

            if (IsListType(targetType, out ITypeSymbol? listElementType))
            {
                return descriptorValues
                    ? TrySerializeDescriptorSequence(
                        collection.Elements,
                        listElementType!,
                        out json)
                    : TrySerializeSequence(
                        collection.Elements,
                        listElementType!,
                        out json);
            }

            if (IsHashSetType(targetType, out ITypeSymbol? setElementType))
            {
                return TrySerializeHashSetElements(
                    collection.Elements,
                    setElementType!,
                    descriptorValues,
                    out json);
            }

            if (IsDictionaryType(targetType, out _, out _) && collection.Elements.Length == 0)
            {
                json = "[]";
                return true;
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDictionaryCreation(
            IObjectCreationOperation creation,
            ITypeSymbol keyType,
            ITypeSymbol valueType,
            bool descriptorValues,
            out string json)
        {
            if (!HasDefaultCollectionConstructor(creation))
            {
                json = string.Empty;
                return false;
            }

            var pairs = new List<string>();
            var pairPositions = new Dictionary<string, int>(StringComparer.Ordinal);
            if (creation.Initializer != null)
            {
                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    IOperation? keyOperation = null;
                    IOperation? valueOperation = null;
                    bool isAddInitializer = false;
                    if (initializer is IInvocationOperation addCall && addCall.Arguments.Length == 2)
                    {
                        keyOperation = addCall.Arguments[0].Value;
                        valueOperation = addCall.Arguments[1].Value;
                        isAddInitializer = true;
                    }
                    else if (initializer is ISimpleAssignmentOperation assignment &&
                        UnwrapDefaultOperation(assignment.Target) is IPropertyReferenceOperation indexer &&
                        indexer.Arguments.Length == 1)
                    {
                        keyOperation = indexer.Arguments[0].Value;
                        valueOperation = assignment.Value;
                    }

                    if (keyOperation == null ||
                        valueOperation == null ||
                        !TrySerializeCollectionElement(
                            keyOperation,
                            keyType,
                            descriptorValues,
                            out string keyJson) ||
                        !TrySerializeCollectionElement(
                            valueOperation,
                            valueType,
                            descriptorValues,
                            out string valueJson))
                    {
                        json = string.Empty;
                        return false;
                    }

                    string canonicalKey = CanonicalHashCollectionValue(
                        keyOperation,
                        keyType,
                        keyJson);
                    if (isAddInitializer && pairPositions.ContainsKey(canonicalKey))
                    {
                        json = string.Empty;
                        return false;
                    }

                    string pairJson = descriptorValues
                        ? "{\"Key\":" + keyJson + ",\"Value\":" + valueJson + "}"
                        : "[" + keyJson + "," + valueJson + "]";
                    if (pairPositions.TryGetValue(canonicalKey, out int pairIndex))
                    {
                        pairs[pairIndex] = pairJson;
                    }
                    else
                    {
                        pairPositions.Add(canonicalKey, pairs.Count);
                        pairs.Add(pairJson);
                    }
                }
            }

            json = "[" + string.Join(",", pairs) + "]";
            return true;
        }

        private static bool TrySerializeHashSetCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            bool descriptorValues,
            out string json)
        {
            var elements = new List<IOperation>();
            if (creation.Initializer != null)
            {
                if (!HasDefaultCollectionConstructor(creation))
                {
                    json = string.Empty;
                    return false;
                }

                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    if (initializer is not IInvocationOperation addCall ||
                        addCall.Arguments.Length != 1)
                    {
                        json = string.Empty;
                        return false;
                    }
                    elements.Add(addCall.Arguments[0].Value);
                }
            }
            else if (creation.Arguments.Length == 0 ||
                HasDefaultCollectionConstructor(creation))
            {
            }
            else if (creation.Arguments.Length == 1)
            {
                IOperation source = UnwrapDefaultOperation(creation.Arguments[0].Value);
                if (source is not IArrayCreationOperation arrayCreation ||
                    arrayCreation.Initializer == null)
                {
                    json = string.Empty;
                    return false;
                }
                elements.AddRange(arrayCreation.Initializer.ElementValues);
            }
            else
            {
                json = string.Empty;
                return false;
            }

            return TrySerializeHashSetElements(
                elements,
                elementType,
                descriptorValues,
                out json);
        }

        private static bool TrySerializeHashSetElements(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            bool descriptorValues,
            out string json)
        {
            var values = new List<string>();
            var seenValues = new HashSet<string>(StringComparer.Ordinal);
            foreach (IOperation element in elements)
            {
                if (!TrySerializeCollectionElement(
                    element,
                    elementType,
                    descriptorValues,
                    out string valueJson))
                {
                    json = string.Empty;
                    return false;
                }
                string canonicalValue = CanonicalHashCollectionValue(
                    element,
                    elementType,
                    valueJson);
                if (!seenValues.Add(canonicalValue))
                    continue;
                values.Add(valueJson);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeCollectionElement(
            IOperation operation,
            ITypeSymbol type,
            bool descriptorValue,
            out string json)
        {
            return descriptorValue
                ? TrySerializeDescriptorDefaultOperation(operation, type, out json)
                : TrySerializeDefaultOperation(operation, type, out json);
        }

        private static bool HasDefaultCollectionConstructor(IObjectCreationOperation creation)
        {
            return creation.Arguments.Length == 0 ||
                (creation.Arguments.Length == 1 &&
                    (IsCapacityArgument(creation.Arguments[0]) ||
                        IsDefaultComparerArgument(creation.Arguments[0]))) ||
                (creation.Arguments.Length == 2 &&
                    IsCapacityArgument(creation.Arguments[0]) &&
                    IsDefaultComparerArgument(creation.Arguments[1]));
        }

        private static bool IsCapacityArgument(IArgumentOperation argument)
        {
            if (argument.Parameter?.Type.SpecialType != SpecialType.System_Int32)
                return false;

            IOperation operation = UnwrapDefaultOperation(argument.Value);
            return operation.ConstantValue.HasValue &&
                operation.ConstantValue.Value is int capacity &&
                capacity >= 0;
        }

        private static string CanonicalHashCollectionValue(
            IOperation operation,
            ITypeSymbol keyType,
            string serializedKey)
        {
            operation = UnwrapDefaultOperation(operation);
            string fullTypeName = keyType.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (fullTypeName == "System.Numerics.Vector2" ||
                fullTypeName == "System.Numerics.Vector3" ||
                fullTypeName == "System.Numerics.Vector4" ||
                fullTypeName == "System.Numerics.Quaternion")
            {
                return CanonicalizeFloatingVectorJson(serializedKey);
            }

            if (!operation.ConstantValue.HasValue || operation.ConstantValue.Value == null)
                return serializedKey;

            if (keyType.SpecialType == SpecialType.System_Single)
            {
                float value = Convert.ToSingle(
                    operation.ConstantValue.Value,
                    CultureInfo.InvariantCulture);
                return value == 0.0f ? "0.0" : serializedKey;
            }
            if (keyType.SpecialType == SpecialType.System_Double)
            {
                double value = Convert.ToDouble(
                    operation.ConstantValue.Value,
                    CultureInfo.InvariantCulture);
                return value == 0.0 ? "0.0" : serializedKey;
            }
            return serializedKey;
        }

        private static string CanonicalizeFloatingVectorJson(string serializedValue)
        {
            if (serializedValue.Length < 2 ||
                serializedValue[0] != '[' ||
                serializedValue[serializedValue.Length - 1] != ']')
            {
                return serializedValue;
            }

            string[] components = serializedValue
                .Substring(1, serializedValue.Length - 2)
                .Split(',');
            for (int i = 0; i < components.Length; i++)
            {
                if (float.TryParse(
                    components[i],
                    NumberStyles.Float,
                    CultureInfo.InvariantCulture,
                    out float value) &&
                    value == 0.0f)
                {
                    components[i] = "0.0";
                }
            }
            return "[" + string.Join(",", components) + "]";
        }

        private static bool IsDefaultComparerArgument(IArgumentOperation argument)
        {
            if (argument.Parameter?.Type is not INamedTypeSymbol parameterType ||
                !parameterType.IsGenericType ||
                parameterType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.IEqualityComparer<T>")
            {
                return false;
            }

            IOperation operation = UnwrapDefaultOperation(argument.Value);
            if (operation is IDefaultValueOperation ||
                (operation.ConstantValue.HasValue && operation.ConstantValue.Value == null))
            {
                return true;
            }
            if (operation is not IPropertyReferenceOperation property || !property.Property.IsStatic)
                return false;

            string containingType = property.Property.ContainingType
                .ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (property.Property.Name == "Ordinal" &&
                containingType == "System.StringComparer")
            {
                return true;
            }

            string constructedFrom = property.Property.ContainingType.IsGenericType
                ? property.Property.ContainingType.ConstructedFrom
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty)
                : string.Empty;
            return property.Property.Name == "Default" &&
                constructedFrom == "System.Collections.Generic.EqualityComparer<T>";
        }

        private static bool IsListType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1)
            {
                return false;
            }

            string constructedFrom = namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (constructedFrom != "System.Collections.Generic.List<T>")
                return false;

            elementType = namedType.TypeArguments[0];
            return true;
        }

        private static bool IsDictionaryType(
            ITypeSymbol type,
            out ITypeSymbol? keyType,
            out ITypeSymbol? valueType)
        {
            keyType = null;
            valueType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 2 ||
                namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.Dictionary<TKey, TValue>")
            {
                return false;
            }

            keyType = namedType.TypeArguments[0];
            valueType = namedType.TypeArguments[1];
            return true;
        }

        private static bool IsHashSetType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1 ||
                namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.HashSet<T>")
            {
                return false;
            }

            elementType = namedType.TypeArguments[0];
            return true;
        }

        private static bool TryGetAssetRefType(
            ITypeSymbol typeSymbol,
            out string assetTypeName,
            out string assetTypeDisplayName)
        {
            assetTypeName = string.Empty;
            assetTypeDisplayName = string.Empty;

            if (typeSymbol is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1)
            {
                return false;
            }

            string constructedFrom = namedType.ConstructedFrom
                .ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (constructedFrom != "Acacia.Engine.AssetRef<T>")
                return false;

            if (namedType.TypeArguments[0] is not INamedTypeSymbol assetType ||
                !InheritsFrom(assetType, "Asset"))
            {
                return false;
            }

            assetTypeName = assetType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            assetTypeDisplayName = AssetReferenceKey(assetType);
            return true;
        }

        private static string AssetReferenceKey(INamedTypeSymbol assetType)
        {
            foreach (AttributeData attr in assetType.GetAttributes())
            {
                if (attr.AttributeClass?.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    != "global::Acacia.Engine.AssetCatalogTypeAttribute")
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

        private static bool IsNativeBackedDynamicField(SerializableFieldInfo field)
        {
            if (field.Category == "string")
                return true;

            if ((field.Category == "array" || field.Category == "list") &&
                (IsSupportedDynamicScalarCategory(field.ElementCategory) ||
                    IsRefElementCategory(field.ElementCategory) ||
                    (field.ElementCategory == "serializable" && field.ElementSubFields != null)))
                return true;

            if (field.Category == "dictionary" &&
                (IsSupportedDynamicScalarCategory(field.KeyCategory) ||
                    (field.KeyCategory == "serializable" && field.KeySubFields != null)) &&
                (IsSupportedDynamicScalarCategory(field.ValueCategory) ||
                    IsRefElementCategory(field.ValueCategory) ||
                    (field.ValueCategory == "serializable" && field.ValueSubFields != null)))
                return true;

            if (field.Category == "hashSet" &&
                (IsSupportedDynamicScalarCategory(field.ElementCategory) ||
                    IsRefElementCategory(field.ElementCategory) ||
                    (field.ElementCategory == "serializable" && field.ElementSubFields != null)))
                return true;

            return false;
        }

        private static bool IsSerializerSupportedField(SerializableFieldInfo field)
        {
            if (IsSerializerReferenceCategory(field.Category))
                return true;

            return IsNativeBackedDynamicField(field);
        }

        private static bool IsSerializerReferenceCategory(string? category)
        {
            switch (category)
            {
                case "nodeRef":
                case "componentRef":
                case "assetRefBare":
                    return true;
                default:
                    return false;
            }
        }

        private static bool IsSupportedDynamicScalarCategory(string? category)
        {
            switch (category)
            {
                case "int":
                case "float":
                case "double":
                case "bool":
                case "long":
                case "byte":
                case "sbyte":
                case "char":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "string":
                case "enum":
                case "Vector2":
                case "Vector3":
                case "Vector4":
                case "Quaternion":
                    return true;
                default:
                    return false;
            }
        }

        private readonly struct EcsFixedFieldManifest
        {
            public string RustType { get; }
            public int Size { get; }
            public int Align { get; }
            public byte TypeTag { get; }

            public EcsFixedFieldManifest(string rustType, int size, int align, byte typeTag)
            {
                RustType = rustType;
                Size = size;
                Align = align;
                TypeTag = typeTag;
            }
        }

        private readonly struct EcsDynamicFieldManifest
        {
            public byte Kind { get; }
            public byte ElementTag { get; }
            public byte KeyTag { get; }
            public byte ValueTag { get; }

            public EcsDynamicFieldManifest(byte kind, byte elementTag, byte keyTag, byte valueTag)
            {
                Kind = kind;
                ElementTag = elementTag;
                KeyTag = keyTag;
                ValueTag = valueTag;
            }
        }

        private static EcsFixedFieldManifest GetEcsFixedFieldManifest(string typeName)
        {
            switch (typeName)
            {
                case "float": return new EcsFixedFieldManifest("f32", 4, 4, 0);
                case "int": return new EcsFixedFieldManifest("i32", 4, 4, 1);
                case "bool": return new EcsFixedFieldManifest("u8", 1, 1, 2);
                case "double": return new EcsFixedFieldManifest("f64", 8, 8, 3);
                case "long": return new EcsFixedFieldManifest("i64", 8, 8, 4);
                case "short": return new EcsFixedFieldManifest("i16", 2, 2, 5);
                case "uint": return new EcsFixedFieldManifest("u32", 4, 4, 6);
                case "ulong": return new EcsFixedFieldManifest("u64", 8, 8, 7);
                case "byte": return new EcsFixedFieldManifest("u8", 1, 1, 12);
                case "sbyte": return new EcsFixedFieldManifest("i8", 1, 1, 14);
                case "ushort": return new EcsFixedFieldManifest("u16", 2, 2, 15);
                case "char": return new EcsFixedFieldManifest("u16", 2, 2, 16);
                case "System.Numerics.Vector2": return new EcsFixedFieldManifest("[f32; 2]", 8, 4, 8);
                case "System.Numerics.Vector3": return new EcsFixedFieldManifest("[f32; 3]", 12, 4, 9);
                case "System.Numerics.Vector4": return new EcsFixedFieldManifest("[f32; 4]", 16, 4, 10);
                case "System.Numerics.Quaternion": return new EcsFixedFieldManifest("[f32; 4]", 16, 4, 11);
                case "assetRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 17);
                // Node/component world references: a 16-byte NodeId UUID (tag 18).
                // The native side remaps this UUID when instantiating a node asset.
                case "nodeRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 18);
                case "componentRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 18);
                default:
                    throw new InvalidOperationException("Unsupported ECS fixed field type: " + typeName);
            }
        }

        private static EcsDynamicFieldManifest GetEcsDynamicFieldManifest(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "string":
                    return new EcsDynamicFieldManifest(0, 0, 0, DynamicTagForCategory(field.Category, field.EnumUnderlyingType));
                case "array":
                    return new EcsDynamicFieldManifest(1, DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "list":
                    return new EcsDynamicFieldManifest(2, DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "dictionary":
                    return new EcsDynamicFieldManifest(
                        3,
                        0,
                        DynamicTagForCategory(field.KeyCategory, field.KeyEnumUnderlyingType),
                        DynamicElementTag(field.ValueCategory, field.ValueEnumUnderlyingType));
                case "hashSet":
                    return new EcsDynamicFieldManifest(
                        4,
                        DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType),
                        0,
                        0);
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic field category: " + field.Category);
            }
        }

        /// <summary>
        /// The dynamic element tag for an array/list element category. Reference
        /// elements map to the fixed ref tags (<c>assetRef</c> → 17, <c>nodeRef</c>
        /// and <c>componentRef</c> → 18); everything else is a scalar/string tag.
        /// Kept distinct from <see cref="DynamicTagForCategory"/> so that dictionary
        /// key/value tags (which forbid references) never resolve to a ref tag.
        /// </summary>
        private static byte DynamicElementTag(string? category, string? enumUnderlyingType)
        {
            switch (category)
            {
                case "assetRef": return 17;
                case "nodeRef":
                case "componentRef": return 18;
                case "serializable": return 19;
                default: return DynamicTagForCategory(category, enumUnderlyingType);
            }
        }

        private static byte DynamicTagForCategory(string? category, string? enumUnderlyingType)
        {
            if (category == "enum")
                return DynamicTagForClrType(enumUnderlyingType);

            switch (category)
            {
                case "float": return 0;
                case "int": return 1;
                case "bool": return 2;
                case "double": return 3;
                case "long": return 4;
                case "short": return 5;
                case "uint": return 6;
                case "ulong": return 7;
                case "Vector2": return 8;
                case "Vector3": return 9;
                case "Vector4": return 10;
                case "Quaternion": return 11;
                case "byte": return 12;
                case "string": return 13;
                case "sbyte": return 14;
                case "ushort": return 15;
                case "char": return 16;
                case "serializable": return 19;
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic scalar category: " + category);
            }
        }

        private static byte DynamicTagForClrType(string? clrType)
        {
            switch (clrType)
            {
                case "System.Single": return 0;
                case "System.Int32": return 1;
                case "System.Boolean": return 2;
                case "System.Double": return 3;
                case "System.Int64": return 4;
                case "System.Int16": return 5;
                case "System.UInt32": return 6;
                case "System.UInt64": return 7;
                case "System.Byte": return 12;
                case "System.SByte": return 14;
                case "System.UInt16": return 15;
                case "System.Char": return 16;
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic scalar CLR type: " + clrType);
            }
        }

        /// <summary>
        /// Check for serialized fields that cannot be represented by the ECS data layer.
        /// </summary>
        private static NativeFieldViolation? GetNativeFieldViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            if (!InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var violations = new List<NativeFieldViolationEntry>();
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IFieldSymbol field)
                    continue;
                if (field.IsStatic || field.IsConst)
                    continue;

                if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                    continue;

                bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");

                if (!isPublic && !hasSerializeField)
                    continue;

                if (IsFixedNativeField(field))
                    continue;

                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                SerializableFieldInfo? info = ClassifySerializableField(field.Name, codeTypeName, fullTypeName, field.Type);

                bool hasAggregateContract = IsSerializableAggregateType(field.Type) ||
                    GetCollectionAggregateRoles(field.Type).Count > 0;
                if (!hasAggregateContract && (info == null || !IsSerializerSupportedField(info)))
                {
                    violations.Add(new NativeFieldViolationEntry(field.Name, fullTypeName));
                }
            }

            if (violations.Count == 0)
            {
                return null;
            }

            return new NativeFieldViolation(
                symbol.Name,
                violations,
                classDecl.Identifier.GetLocation());
        }

        private static NativeAggregateViolation? GetNativeAggregateViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol ||
                symbol.IsAbstract ||
                !InheritsFrom(symbol, BehaviourName) ||
                IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var sites = new List<NativeAggregateViolationSite>();
            Compilation compilation = ctx.SemanticModel.Compilation;
            foreach (IFieldSymbol field in GetSerializedScriptFields(symbol))
            {
                Location fieldLocation = field.Locations.FirstOrDefault(
                    location => location.IsInSource) ?? classDecl.Identifier.GetLocation();
                if (field.Type is INamedTypeSymbol aggregateType &&
                    IsSerializableAggregateType(field.Type))
                {
                    if (!TryAnalyzeAggregateType(
                        aggregateType,
                        collectionRole: false,
                        field.Name,
                        out List<AggregateLeafInfo> leaves,
                        out string layoutError))
                    {
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name,
                            layoutError,
                            isInitializer: false,
                            fieldLocation));
                        continue;
                    }

                    if (!TryGetAggregateLeafDefaults(
                        field,
                        leaves,
                        compilation,
                        out _,
                        out string initializerError))
                    {
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name,
                            initializerError,
                            isInitializer: true,
                            GetFieldInitializerLocation(field) ?? fieldLocation));
                    }
                    continue;
                }

                List<AggregateRoleInfo> roles = GetCollectionAggregateRoles(field.Type);
                bool rolesValid = roles.Count > 0;
                foreach (AggregateRoleInfo role in roles)
                {
                    if (!TryAnalyzeAggregateType(
                        role.Type,
                        collectionRole: true,
                        field.Name + "." + role.Name,
                        out _,
                        out string roleError))
                    {
                        rolesValid = false;
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name + "." + role.Name,
                            roleError,
                            isInitializer: false,
                            fieldLocation));
                    }
                }

                if (roles.Count > 0 && rolesValid &&
                    TryGetFieldInitializerOperation(field, compilation, out IOperation? initializer) &&
                    initializer != null &&
                    !TrySerializeDefaultOperation(initializer, field.Type, out _))
                {
                    sites.Add(new NativeAggregateViolationSite(
                        field.Name,
                        $"aggregate collection initializer at '{field.Name}' contains a non-defaultable value",
                        isInitializer: true,
                        GetFieldInitializerLocation(field) ?? fieldLocation));
                }
            }

            return sites.Count == 0
                ? null
                : new NativeAggregateViolation(
                    symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    sites);
        }

        private static List<AggregateRoleInfo> GetCollectionAggregateRoles(ITypeSymbol type)
        {
            var roles = new List<AggregateRoleInfo>();
            if (type is IArrayTypeSymbol array &&
                array.Rank == 1 &&
                array.ElementType is INamedTypeSymbol arrayElement &&
                IsSerializableAggregateType(arrayElement))
            {
                roles.Add(new AggregateRoleInfo("element", arrayElement));
                return roles;
            }

            if (IsListType(type, out ITypeSymbol? listElement) &&
                listElement is INamedTypeSymbol listAggregate &&
                IsSerializableAggregateType(listAggregate))
            {
                roles.Add(new AggregateRoleInfo("element", listAggregate));
                return roles;
            }

            if (IsHashSetType(type, out ITypeSymbol? setElement) &&
                setElement is INamedTypeSymbol setAggregate &&
                IsSerializableAggregateType(setAggregate))
            {
                roles.Add(new AggregateRoleInfo("element", setAggregate));
                return roles;
            }

            if (IsDictionaryType(type, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
            {
                if (keyType is INamedTypeSymbol keyAggregate &&
                    IsSerializableAggregateType(keyAggregate))
                {
                    roles.Add(new AggregateRoleInfo("key", keyAggregate));
                }
                if (valueType is INamedTypeSymbol valueAggregate &&
                    IsSerializableAggregateType(valueAggregate))
                {
                    roles.Add(new AggregateRoleInfo("value", valueAggregate));
                }
            }
            return roles;
        }

        private static Location? GetFieldInitializerLocation(IFieldSymbol field)
        {
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax.DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }
                if (declarator?.Initializer != null)
                    return declarator.Initializer.GetLocation();
            }
            return null;
        }

        private static PartialRequirementViolation? GetPartialRequirementViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (classDecl.Modifiers.Any(SyntaxKind.PartialKeyword))
            {
                return null;
            }

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            if (!InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var fields = new List<string>();
            var seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != "AcaciaScript")
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;
                    if (HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
                    if (isDerived)
                    {
                        if (isPublic || (hasSerializeField && IsInheritedFieldAccessible(field)))
                        {
                            fields.Add(field.Name);
                        }
                    }
                    else if (isPublic || hasSerializeField)
                    {
                        fields.Add(field.Name);
                    }
                }
                current = current.BaseType;
            }

            if (fields.Count == 0)
            {
                return null;
            }

            return new PartialRequirementViolation(
                symbol.Name,
                fields,
                classDecl.Identifier.GetLocation());
        }

        private static UnsupportedScriptShapeViolation? GetUnsupportedScriptShapeViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            if (!InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (!IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            return new UnsupportedScriptShapeViolation(
                symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                classDecl.Identifier.GetLocation());
        }

        private static ConstructorFieldWriteViolation? GetConstructorFieldWriteViolation(
            GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol ||
                !InheritsFrom(symbol, BehaviourName) ||
                IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var sites = new List<ConstructorFieldWriteSite>();
            foreach (ConstructorDeclarationSyntax constructor in
                classDecl.Members.OfType<ConstructorDeclarationSyntax>())
            {
                IOperation? root = ctx.SemanticModel.GetOperation(constructor);
                if (root == null)
                    continue;

                foreach (IOperation operation in EnumerateOperations(root))
                {
                    IFieldSymbol? field = GetWrittenField(operation);
                    if (field == null || !IsWovenSerializedScriptField(field))
                        continue;

                    sites.Add(new ConstructorFieldWriteSite(
                        field.Name,
                        operation.Syntax.GetLocation()));
                }
            }

            if (sites.Count == 0)
                return null;

            return new ConstructorFieldWriteViolation(
                symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                sites);
        }

        private static NativeCollectionInitializerViolation? GetNativeCollectionInitializerViolation(
            GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol ||
                !InheritsFrom(symbol, BehaviourName) ||
                IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var sites = new List<NativeCollectionInitializerSite>();
            foreach (IFieldSymbol field in symbol.GetMembers().OfType<IFieldSymbol>())
            {
                if (!IsSerializedScriptField(field))
                    continue;

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                SerializableFieldInfo? info = ClassifySerializableField(
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    useAccessor: RequiresFieldAccessor(field));
                if (info == null ||
                    (info.Category != "dictionary" && info.Category != "hashSet") ||
                    !IsNativeBackedDynamicField(info) ||
                    GetCollectionAggregateRoles(field.Type).Count > 0)
                {
                    continue;
                }

                foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
                {
                    SyntaxNode syntax = syntaxReference.GetSyntax();
                    VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                    if (declarator == null)
                    {
                        declarator = syntax.DescendantNodesAndSelf()
                            .OfType<VariableDeclaratorSyntax>()
                            .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                    }
                    if (declarator?.Initializer == null)
                        continue;

                    SemanticModel semanticModel = ctx.SemanticModel.Compilation
                        .GetSemanticModel(declarator.SyntaxTree);
                    IOperation? operation = semanticModel.GetOperation(declarator.Initializer.Value);
                    if (operation == null ||
                        !TrySerializeDefaultOperation(operation, field.Type, out _))
                    {
                        sites.Add(new NativeCollectionInitializerSite(
                            field.Name,
                            declarator.Initializer.GetLocation()));
                    }
                }
            }

            return sites.Count == 0
                ? null
                : new NativeCollectionInitializerViolation(
                    symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    sites);
        }

        private static IEnumerable<IOperation> EnumerateOperations(IOperation root)
        {
            var pending = new Stack<IOperation>();
            pending.Push(root);
            while (pending.Count > 0)
            {
                IOperation operation = pending.Pop();
                if (operation is IAnonymousFunctionOperation ||
                    operation is ILocalFunctionOperation)
                {
                    continue;
                }
                yield return operation;
                foreach (IOperation child in operation.ChildOperations)
                    pending.Push(child);
            }
        }

        private static IFieldSymbol? GetWrittenField(IOperation operation)
        {
            IOperation? target = null;
            if (operation is ISimpleAssignmentOperation assignment)
                target = assignment.Target;
            else if (operation is ICompoundAssignmentOperation compoundAssignment)
                target = compoundAssignment.Target;
            else if (operation is IIncrementOrDecrementOperation incrementOrDecrement)
                target = incrementOrDecrement.Target;

            if (target == null)
                return null;

            target = UnwrapDefaultOperation(target);
            if (target is not IFieldReferenceOperation fieldReference ||
                fieldReference.Instance == null ||
                UnwrapDefaultOperation(fieldReference.Instance) is not IInstanceReferenceOperation)
            {
                return null;
            }
            return fieldReference.Field;
        }

        private static bool IsSerializedScriptField(IFieldSymbol field)
        {
            if (field.IsStatic || field.IsConst ||
                HasAttribute(field, "NonSerializedAttribute", "NonSerialized"))
            {
                return false;
            }

            return field.DeclaredAccessibility == Accessibility.Public ||
                HasAttribute(field, "SerializeFieldAttribute", "SerializeField");
        }

        private static IEnumerable<IFieldSymbol> GetSerializedScriptFields(INamedTypeSymbol symbol)
        {
            INamedTypeSymbol? current = symbol;
            while (current != null && current.Name != BehaviourName)
            {
                foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>())
                {
                    if (IsSerializedScriptField(field))
                        yield return field;
                }
                current = current.BaseType;
            }
        }

        private static bool IsWovenSerializedScriptField(IFieldSymbol field)
        {
            if (!IsSerializedScriptField(field))
                return false;
            if (IsFixedNativeField(field))
                return true;

            string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            SerializableFieldInfo? info = ClassifySerializableField(
                field.Name,
                codeTypeName,
                fullTypeName,
                field.Type,
                useAccessor: RequiresFieldAccessor(field));
            if (info != null && IsNativeBackedDynamicField(info))
                return true;
            return field.Type is INamedTypeSymbol aggregateType &&
                IsSerializableAggregateType(field.Type) &&
                TryAnalyzeAggregateType(
                    aggregateType,
                    collectionRole: false,
                    field.Name,
                    out _,
                    out _);
        }

        private static bool IsUnsupportedScriptShape(INamedTypeSymbol symbol)
        {
            return symbol.ContainingType != null || symbol.IsGenericType;
        }

        private static bool HasAttribute(IFieldSymbol field, string fullName, string shortName)
        {
            foreach (var attr in field.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (attrName == fullName || attrName == shortName)
                    return true;
            }
            return false;
        }

        private static bool RequiresFieldAccessor(IFieldSymbol field)
        {
            switch (field.DeclaredAccessibility)
            {
                case Accessibility.Public:
                case Accessibility.Internal:
                case Accessibility.ProtectedOrInternal:
                    return false;
                default:
                    return true;
            }
        }

        private const byte CB_AWAKE = 1 << 0;
        private const byte CB_START = 1 << 1;
        private const byte CB_UPDATE = 1 << 2;
        private const byte CB_FIXED = 1 << 3;
        private const byte CB_LATE = 1 << 4;
        private const byte CB_ON_ENABLE = 1 << 5;
        private const byte CB_ON_DISABLE = 1 << 6;
        private const byte CB_DESTROY = 1 << 7;

        private static byte ComputeCallbackMask(INamedTypeSymbol symbol)
        {
            byte mask = 0;
            foreach (INamedTypeSymbol iface in symbol.AllInterfaces)
            {
                switch (iface.Name)
                {
                    case "IStart": mask |= CB_START; break;
                    case "IUpdate": mask |= CB_UPDATE; break;
                    case "IFixedUpdate": mask |= CB_FIXED; break;
                    case "ILateUpdate": mask |= CB_LATE; break;
                    case "IOnDestroy": mask |= CB_DESTROY; break;
                    case "IAwake": mask |= CB_AWAKE; break;
                    case "IOnEnable": mask |= CB_ON_ENABLE; break;
                    case "IOnDisable": mask |= CB_ON_DISABLE; break;
                }
            }
            return mask;
        }

        internal static bool InheritsFrom(INamedTypeSymbol symbol, string baseName)
        {
            INamedTypeSymbol? current = symbol.BaseType;
            while (current != null)
            {
                if (current.Name == baseName)
                {
                    return true;
                }
                current = current.BaseType;
            }
            return false;
        }

        internal static string GetScriptDimension(INamedTypeSymbol symbol)
        {
            if (InheritsFrom(symbol, "AcaciaScript2D"))
            {
                return "2d";
            }

            if (InheritsFrom(symbol, "AcaciaScript3D"))
            {
                return "3d";
            }

            return "general";
        }

        private static InterfaceViolation? GetInterfaceViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            var violations = new List<InterfaceViolationEntry>();
            foreach (INamedTypeSymbol iface in symbol.AllInterfaces)
            {
                if (InterfaceConstraints.TryGetValue(iface.Name, out string? requiredBase))
                {
                    if (!InheritsFrom(symbol, requiredBase))
                    {
                        violations.Add(new InterfaceViolationEntry(iface.Name, requiredBase));
                    }
                }
            }

            if (violations.Count == 0)
            {
                return null;
            }

            return new InterfaceViolation(
                symbol.Name,
                violations,
                classDecl.Identifier.GetLocation());
        }

        // A `partial class` declared across multiple files reaches the syntax
        // provider once per declaration but resolves to a single symbol — keep the
        // first hit per fully qualified name so we don't emit duplicate
        // Deserialize/Factory members.
        private static List<BehaviourInfo> DedupBehaviours(ImmutableArray<BehaviourInfo?> behavioursArray)
        {
            List<BehaviourInfo> behaviours = new List<BehaviourInfo>();
            HashSet<string> seenFqn = new HashSet<string>(StringComparer.Ordinal);
            foreach (BehaviourInfo? item in behavioursArray)
            {
                if (item == null)
                    continue;
                if (!seenFqn.Add(item.FullyQualifiedName))
                    continue;
                behaviours.Add(item);
            }
            return behaviours;
        }

        // Namespace all module facades live under; each game assembly gets one
        // child namespace keyed by a sanitized + hashed assembly name so two
        // referenced libraries never collide on the same facade type (CS0433).
        private const string ModuleFacadeRootNamespace = "Acacia.Generated.Modules";
        private const string ModuleFacadeTypeName = "AcaciaGeneratedModule";

        // Emits the per-assembly public registration facade. The entry assembly's
        // bootstrap calls these public methods to register library scripts without
        // needing cross-assembly `internal` access or any reflection scan. Every
        // method forwards to the assembly-local generated registration classes.
        private static string BuildGeneratedModuleFacade(string? assemblyName)
        {
            string ns = ModuleFacadeNamespace(assemblyName);
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine($"namespace {ns}");
            sb.AppendLine("{");
            sb.AppendLine("    /// <summary>");
            sb.AppendLine("    /// Public registration entry points for this game assembly. Invoked by");
            sb.AppendLine("    /// the entry assembly's GeneratedRuntimeBootstrap; not intended for");
            sb.AppendLine("    /// direct use by game code.");
            sb.AppendLine("    /// </summary>");
            sb.AppendLine("    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]");
            sb.AppendLine($"    public static class {ModuleFacadeTypeName}");
            sb.AppendLine("    {");
            sb.AppendLine("        public static void RegisterScriptsForNativeHost()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.ScriptRegistration.RegisterAll();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public static void RegisterScriptFactoriesManagedOnly()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.ScriptRegistration.RegisterManagedFactories();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public static void RegisterData()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.DataRegistration.RegisterAll();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public static void RegisterSerializers()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.GeneratedScriptSerializer.Register();");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string ModuleFacadeNamespace(string? assemblyName)
        {
            string name = string.IsNullOrEmpty(assemblyName) ? "GameAssembly" : assemblyName!;
            ulong hash = XxHash64.Hash(Encoding.UTF8.GetBytes(name));
            string suffix = ((uint)hash).ToString("x8", CultureInfo.InvariantCulture);
            return $"{ModuleFacadeRootNamespace}.{SanitizeNamespaceSegment(name)}_{suffix}";
        }

        private static string SanitizeNamespaceSegment(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length);
            foreach (char c in value)
            {
                sb.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
            }
            if (sb.Length == 0 || char.IsDigit(sb[0]))
            {
                sb.Insert(0, '_');
            }
            return sb.ToString();
        }

        // Walks the referenced assemblies of the entry compilation once, returning
        // the fully-qualified facade calls to drive plus the names of assemblies
        // that ship scripts but were never woven (for ACACIA006).
        private static ReferencedModuleScan ScanReferencedModules(Compilation compilation)
        {
            INamedTypeSymbol? acaciaScript = compilation.GetTypeByMetadataName("Acacia.Engine.AcaciaScript");
            List<string> facades = new List<string>();
            List<string> unwoven = new List<string>();

            foreach (IAssemblySymbol asm in compilation.SourceModule.ReferencedAssemblySymbols)
            {
                // Only assemblies that reference Acacia.Engine can contain scripts or
                // our generated facade; skip the BCL/third-party libraries entirely.
                //
                // This is also what (correctly) exempts Acacia.Engine ITSELF from
                // ACACIA006. The engine defines AcaciaScript and ships engine-side
                // subclasses (Cinemachine, Timeline, AgentBrain), but it is the one
                // AcaciaScript-bearing assembly that does not reference "Acacia.Engine"
                // (it *is* Acacia.Engine), so AssemblyReferencesEngine returns false and
                // it never reaches the facade/unwoven checks below. The exemption is
                // therefore keyed on assembly identity, not a brittle name match against
                // the engine's own DLL name. Engine components register through a
                // DIFFERENT mechanism than game facades: the engine's own generated
                // Acacia.Engine.ScriptRegistration.RegisterAll() is called by name from
                // the runtime bootstrap (see BuildGeneratedModuleFacade), so no
                // per-assembly facade is expected or required for it. The engine being
                // IL-woven at engine build (it now carries [AcaciaWeaved]) does not
                // affect this scan, which keys on the facade type and AcaciaScript
                // subclasses, never on the weave marker.
                if (!AssemblyReferencesEngine(asm))
                    continue;

                INamedTypeSymbol? facade = FindGeneratedModuleFacade(asm);
                if (facade != null)
                {
                    facades.Add(facade.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat));
                    continue;
                }

                if (acaciaScript != null && ContainsAcaciaScript(asm.GlobalNamespace, acaciaScript))
                {
                    unwoven.Add(asm.Name);
                }
            }

            facades.Sort(StringComparer.Ordinal);
            unwoven.Sort(StringComparer.Ordinal);
            return new ReferencedModuleScan(
                ImmutableArray.CreateRange(facades),
                ImmutableArray.CreateRange(unwoven));
        }

        private static bool AssemblyReferencesEngine(IAssemblySymbol asm)
        {
            foreach (IModuleSymbol module in asm.Modules)
            {
                foreach (AssemblyIdentity identity in module.ReferencedAssemblies)
                {
                    if (string.Equals(identity.Name, "Acacia.Engine", StringComparison.Ordinal))
                        return true;
                }
            }
            return false;
        }

        private static INamedTypeSymbol? FindGeneratedModuleFacade(IAssemblySymbol asm)
        {
            INamespaceSymbol? modulesNs = GetChildNamespace(
                GetChildNamespace(
                    GetChildNamespace(asm.GlobalNamespace, "Acacia"),
                    "Generated"),
                "Modules");
            if (modulesNs == null)
                return null;

            foreach (INamespaceSymbol child in modulesNs.GetNamespaceMembers())
            {
                foreach (INamedTypeSymbol type in child.GetTypeMembers(ModuleFacadeTypeName))
                {
                    if (type.DeclaredAccessibility == Accessibility.Public)
                        return type;
                }
            }
            return null;
        }

        private static INamespaceSymbol? GetChildNamespace(INamespaceSymbol? parent, string name)
        {
            if (parent == null)
                return null;
            foreach (INamespaceSymbol child in parent.GetNamespaceMembers())
            {
                if (string.Equals(child.Name, name, StringComparison.Ordinal))
                    return child;
            }
            return null;
        }

        private static bool ContainsAcaciaScript(INamespaceSymbol ns, INamedTypeSymbol acaciaScript)
        {
            foreach (INamedTypeSymbol type in ns.GetTypeMembers())
            {
                if (TypeOrNestedInheritsAcaciaScript(type, acaciaScript))
                    return true;
            }
            foreach (INamespaceSymbol child in ns.GetNamespaceMembers())
            {
                if (ContainsAcaciaScript(child, acaciaScript))
                    return true;
            }
            return false;
        }

        private static bool TypeOrNestedInheritsAcaciaScript(INamedTypeSymbol type, INamedTypeSymbol acaciaScript)
        {
            if (type.TypeKind == TypeKind.Class && !type.IsAbstract)
            {
                for (INamedTypeSymbol? current = type.BaseType; current != null; current = current.BaseType)
                {
                    if (SymbolEqualityComparer.Default.Equals(current, acaciaScript))
                        return true;
                }
            }
            foreach (INamedTypeSymbol nested in type.GetTypeMembers())
            {
                if (TypeOrNestedInheritsAcaciaScript(nested, acaciaScript))
                    return true;
            }
            return false;
        }

        private sealed class ReferencedModuleScan : IEquatable<ReferencedModuleScan>
        {
            public ReferencedModuleScan(ImmutableArray<string> moduleFacades, ImmutableArray<string> unwovenAssemblies)
            {
                ModuleFacades = moduleFacades;
                UnwovenAssemblies = unwovenAssemblies;
            }

            public ImmutableArray<string> ModuleFacades { get; }

            public ImmutableArray<string> UnwovenAssemblies { get; }

            public bool Equals(ReferencedModuleScan? other)
            {
                if (other is null)
                    return false;
                return ModuleFacades.SequenceEqual(other.ModuleFacades, StringComparer.Ordinal)
                    && UnwovenAssemblies.SequenceEqual(other.UnwovenAssemblies, StringComparer.Ordinal);
            }

            public override bool Equals(object? obj) => Equals(obj as ReferencedModuleScan);

            public override int GetHashCode()
            {
                int hash = 17;
                foreach (string facade in ModuleFacades)
                    hash = (hash * 31) + StringComparer.Ordinal.GetHashCode(facade);
                foreach (string name in UnwovenAssemblies)
                    hash = (hash * 31) + StringComparer.Ordinal.GetHashCode(name);
                return hash;
            }
        }

        private static string BuildRegistration(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class ScriptRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        internal static void RegisterManagedFactories()");
            sb.AppendLine("        {");
            foreach (BehaviourInfo b in behaviours)
            {
                string runtimeName = b.FullyQualifiedName;
                foreach (string alias in b.TypeAliases)
                {
                    sb.AppendLine($"            ScriptRuntime.RegisterManagedScriptFactory(0x{b.TypeId:X16}UL, {JsonString(alias)}, 0x{b.CallbackMask:X2}, static () => new {b.CodeQualifiedName}());");
                }
                sb.AppendLine($"            ScriptRuntime.RegisterManagedScriptFactory<{b.CodeQualifiedName}>(0x{b.TypeId:X16}UL, {JsonString(runtimeName)}, 0x{b.CallbackMask:X2}, static () => new {b.CodeQualifiedName}());");
            }
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");
            sb.AppendLine("            RegisterManagedFactories();");
            foreach (BehaviourInfo b in behaviours)
            {
                string runtimeName = b.FullyQualifiedName;
                sb.AppendLine($"            ScriptRuntime.RegisterScript(0x{b.TypeId:X16}UL, {JsonString(runtimeName)}, 0x{b.CallbackMask:X2});");
                if (b.ExecutionOrder != 0)
                {
                    sb.AppendLine($"            ScriptRuntime.SetScriptExecutionOrder(0x{b.TypeId:X16}UL, {b.ExecutionOrder});");
                }
                if (b.DisallowMultiple)
                {
                    sb.AppendLine($"            ScriptRuntime.SetScriptDisallowMultiple(0x{b.TypeId:X16}UL, 1);");
                }
                if (b.RequiredComponentTypeIds.Count > 0)
                {
                    sb.Append($"            ScriptRuntime.SetScriptRequiredComponents(0x{b.TypeId:X16}UL, new ulong[] {{ ");
                    for (int i = 0; i < b.RequiredComponentTypeIds.Count; i++)
                    {
                        if (i > 0) sb.Append(", ");
                        sb.Append($"0x{b.RequiredComponentTypeIds[i]:X16}UL");
                    }
                    sb.AppendLine(" });");
                }
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildRuntimeBootstrap(ImmutableArray<string> moduleFacades)
        {
            StringBuilder sb = new StringBuilder();

            // Emits `<facade>.<method>();` for every referenced game module so the
            // entry bootstrap drives registration for library assemblies too.
            void AppendModuleCalls(string indent, string method)
            {
                foreach (string facade in moduleFacades)
                {
                    sb.AppendLine($"{indent}{facade}.{method}();");
                }
            }

            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System.Runtime.InteropServices;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    public static class GeneratedRuntimeBootstrap");
            sb.AppendLine("    {");
            sb.AppendLine("        [System.Runtime.CompilerServices.ModuleInitializer]");
            sb.AppendLine("        public static void Initialize()");
            sb.AppendLine("        {");
            sb.AppendLine("            InitializeManagedOnly();");
            // NativeLibrary.SetDllImportResolver is per-assembly, so user-script
            // native imports are only covered if the resolver is installed on
            // THIS (the user game) assembly.
            sb.AppendLine("            ScriptBridge.InstallPluginResolver(typeof(GeneratedRuntimeBootstrap).Assembly);");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#if ACACIA_BROWSER");
            sb.AppendLine("        public static int Main() => 0;");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_BROWSER");
            // Native AOT FFI exports use named EntryPoints.
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"acacia_managed_init\")]");
            sb.AppendLine("        public static int NativeInit()");
            sb.AppendLine("        {");
            sb.AppendLine("            return InitializeForAcaciaHostManaged();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"acacia_managed_version\")]");
            sb.AppendLine("        public static int NativeVersion()");
            sb.AppendLine("        {");
            sb.AppendLine("            return 2;");
            sb.AppendLine("        }");
            sb.AppendLine();
            // Script-callback entry points route through ScriptBridge.Guard for
            // parity with the engine assembly's own exports: Guard marks the
            // script-dispatch thread (the woven field accessors' thread check),
            // scopes the entity/transform frame caches, and contains managed
            // exceptions that must not unwind across the unmanaged boundary.
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_awake\")]");
            sb.AppendLine("        public static void NativeOnAwake(ulong gcHandle, ulong entityBits) => ScriptBridge.Guard(\"OnAwake\", gcHandle, () => ScriptBridge.InvokeAwake(gcHandle, entityBits));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_begin_script_frame\")]");
            sb.AppendLine("        public static void NativeBeginScriptFrame() => ScriptBridge.InvokeBeginScriptFrame();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_end_script_frame\")]");
            sb.AppendLine("        public static void NativeEndScriptFrame() => ScriptBridge.InvokeEndScriptFrame();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_enable\")]");
            sb.AppendLine("        public static void NativeOnEnable(ulong gcHandle, ulong entityBits) => ScriptBridge.Guard(\"OnEnable\", gcHandle, () => ScriptBridge.InvokeEnable(gcHandle, entityBits));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_disable\")]");
            sb.AppendLine("        public static void NativeOnDisable(ulong gcHandle, ulong entityBits) => ScriptBridge.Guard(\"OnDisable\", gcHandle, () => ScriptBridge.InvokeDisable(gcHandle, entityBits));");
            sb.AppendLine();
            sb.AppendLine("        // The batched phase crossing: Rust walks the script slots once per");
            sb.AppendLine("        // phase and hands the ordered entry array to this single export;");
            sb.AppendLine("        // ScriptBridge.InvokeDispatchBatch loops Start/callback work with");
            sb.AppendLine("        // per-script guard isolation and overlay bracketing.");
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_dispatch_batch\")]");
            sb.AppendLine("        public static void NativeDispatchBatch(nint entriesPtr, int count, uint phase, float deltaTime) => ScriptBridge.InvokeDispatchBatch(entriesPtr, count, phase, deltaTime);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_destroy\")]");
            sb.AppendLine("        public static void NativeOnDestroy(ulong gcHandle, ulong entityBits) => ScriptBridge.Guard(\"OnDestroy\", gcHandle, () => ScriptBridge.InvokeDestroy(gcHandle, entityBits));");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D");
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_collision_3d\")]");
            sb.AppendLine("        public static void NativeOnCollision3D(ulong gcHandle, ulong entityBits, ulong otherEntityBits, byte kind, nint contactsPtr, int contactsLen, float totalImpulse) => ScriptBridge.Guard(\"OnCollision3D\", gcHandle, () => ScriptBridge.InvokeCollision3D(gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalImpulse));");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D");
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_trigger_3d\")]");
            sb.AppendLine("        public static void NativeOnTrigger3D(ulong gcHandle, ulong entityBits, ulong otherEntityBits, byte kind) => ScriptBridge.Guard(\"OnTrigger3D\", gcHandle, () => ScriptBridge.InvokeTrigger3D(gcHandle, entityBits, otherEntityBits, kind));");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D");
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_collision_2d\")]");
            sb.AppendLine("        public static void NativeOnCollision2D(ulong gcHandle, ulong entityBits, ulong otherEntityBits, byte kind, nint contactsPtr, int contactsLen, float totalNormalImpulse, float totalTangentImpulse) => ScriptBridge.Guard(\"OnCollision2D\", gcHandle, () => ScriptBridge.InvokeCollision2D(gcHandle, entityBits, otherEntityBits, kind, contactsPtr, contactsLen, totalNormalImpulse, totalTangentImpulse));");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D");
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_trigger_2d\")]");
            sb.AppendLine("        public static void NativeOnTrigger2D(ulong gcHandle, ulong entityBits, ulong otherEntityBits, byte kind) => ScriptBridge.Guard(\"OnTrigger2D\", gcHandle, () => ScriptBridge.InvokeTrigger2D(gcHandle, entityBits, otherEntityBits, kind));");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_swap_events\")]");
            sb.AppendLine("        public static void NativeSwapEvents() => ScriptBridge.Guard(\"SwapEvents\", 0, ScriptBridge.InvokeSwapEvents);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_enter\")]");
            sb.AppendLine("        public static int NativePlayEnter(nint bufPtr, int bufLen, nint outBufPtrPtr, nint outBufLenPtr) => PlayModeRuntime.InvokeEnter(bufPtr, bufLen, outBufPtrPtr, outBufLenPtr);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_exit\")]");
            sb.AppendLine("        public static void NativePlayExit() => PlayModeRuntime.InvokeExit();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_free\")]");
            sb.AppendLine("        public static void NativePlayFree(nint ptr) => PlayModeRuntime.InvokeFree(ptr);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_load\")]");
            sb.AppendLine("        public static int NativeDataLoad(nint assetIdPtr, int assetIdLen, ulong typeId, nint tomlPtr, int tomlLen) => DataBridge.InvokeLoadDataAsset(assetIdPtr, assetIdLen, typeId, tomlPtr, tomlLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_evict\")]");
            sb.AppendLine("        public static int NativeDataEvict(nint assetIdPtr, int assetIdLen) => DataBridge.InvokeEvictDataAsset(assetIdPtr, assetIdLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_reload\")]");
            sb.AppendLine("        public static int NativeDataReload(nint assetIdPtr, int assetIdLen, nint tomlPtr, int tomlLen) => DataBridge.InvokeReloadDataAsset(assetIdPtr, assetIdLen, tomlPtr, tomlLen);");
            sb.AppendLine();
            // Native AOT host entry (called from crates/acacia-scripting/src/hosting/bridge.rs).
            // Calls InitializeForAcaciaHostManaged(), which stays `internal` so it
            // is reachable elsewhere in the game assembly but not exposed outside it.
            sb.AppendLine("        [UnmanagedCallersOnly]");
            sb.AppendLine("        public static int InitializeForAcaciaHost()");
            sb.AppendLine("        {");
            sb.AppendLine("            return InitializeForAcaciaHostManaged();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("        internal static int InitializeForAcaciaHostManaged()");
            sb.AppendLine("        {");
            sb.AppendLine("            try");
            sb.AppendLine("            {");
            sb.AppendLine("                System.Environment.SetEnvironmentVariable(\"ACACIA_MANAGED_BOOTSTRAP_ERROR\", null);");
            sb.AppendLine("                if (ScriptRuntime.HasNativeRegistrationHost)");
            sb.AppendLine("                {");
            sb.AppendLine("                    ScriptRegistration.RegisterAll();");
            AppendModuleCalls("                    ", "RegisterScriptsForNativeHost");
            sb.AppendLine("                    ScriptRuntime.LoadFieldMapForRegisteredScripts();");
            sb.AppendLine("                    DataRegistration.RegisterAll();");
            AppendModuleCalls("                    ", "RegisterData");
            sb.AppendLine("                }");
            sb.AppendLine("                else");
            sb.AppendLine("                {");
            sb.AppendLine("                    ScriptRegistration.RegisterManagedFactories();");
            AppendModuleCalls("                    ", "RegisterScriptFactoriesManagedOnly");
            sb.AppendLine("                }");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSerializers");
            sb.AppendLine("                return 0;");
            sb.AppendLine("            }");
            sb.AppendLine("            catch (System.Exception ex)");
            sb.AppendLine("            {");
            sb.AppendLine("                var message = ex.ToString();");
            sb.AppendLine("                System.Environment.SetEnvironmentVariable(\"ACACIA_MANAGED_BOOTSTRAP_ERROR\", message);");
            sb.AppendLine("                System.Console.Error.WriteLine(\"Acacia managed bootstrap failed: \" + message);");
            sb.AppendLine("                return -1;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#if ACACIA_BROWSER");
            sb.AppendLine("        internal static int InitializeForAcaciaBrowserHostManaged()");
            sb.AppendLine("        {");
            sb.AppendLine("            try");
            sb.AppendLine("            {");
            sb.AppendLine("                ScriptRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterScriptsForNativeHost");
            sb.AppendLine("                DataRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterData");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSerializers");
            sb.AppendLine("                return 0;");
            sb.AppendLine("            }");
            sb.AppendLine("            catch (System.Exception ex)");
            sb.AppendLine("            {");
            sb.AppendLine("                System.Console.Error.WriteLine(\"Acacia browser managed bootstrap failed: \" + ex);");
            sb.AppendLine("                return -1;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("        private static void InitializeManagedOnly()");
            sb.AppendLine("        {");
            sb.AppendLine("            ScriptRegistration.RegisterManagedFactories();");
            AppendModuleCalls("            ", "RegisterScriptFactoriesManagedOnly");
            sb.AppendLine("            GeneratedScriptSerializer.Register();");
            AppendModuleCalls("            ", "RegisterSerializers");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildFactory(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class ScriptFactory");
            sb.AppendLine("    {");
            sb.AppendLine("        internal static AcaciaScript? Create(ulong id) => id switch");
            sb.AppendLine("        {");
            foreach (BehaviourInfo b in behaviours)
            {
                sb.AppendLine($"            0x{b.TypeId:X16}UL => new {b.CodeQualifiedName}(),");
            }
            sb.AppendLine("            _ => null,");
            sb.AppendLine("        };");
            sb.AppendLine();
            sb.AppendLine("        internal static bool TryCreateByName(string name, out ulong id, out byte callbackMask, out AcaciaScript? instance)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (name)");
            sb.AppendLine("            {");

            foreach (BehaviourInfo b in behaviours)
            {
                foreach (string alias in b.TypeAliases)
                {
                    sb.AppendLine($"                case {JsonString(alias)}:");
                }
                sb.AppendLine($"                case {JsonString(b.FullyQualifiedName)}:");
                sb.AppendLine($"                    id = 0x{b.TypeId:X16}UL;");
                sb.AppendLine($"                    callbackMask = 0x{b.CallbackMask:X2};");
                sb.AppendLine($"                    instance = new {b.CodeQualifiedName}();");
                sb.AppendLine("                    return true;");
            }

            sb.AppendLine("                default:");
            sb.AppendLine("                    id = 0UL;");
            sb.AppendLine("                    callbackMask = 0;");
            sb.AppendLine("                    instance = null;");
            sb.AppendLine("                    return false;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string GetStructSimpleName(string codeQualifiedName)
        {
            string name = codeQualifiedName;
            if (name.StartsWith("global::"))
            {
                name = name.Substring("global::".Length);
            }
            int lastDot = name.LastIndexOf('.');
            if (lastDot >= 0)
            {
                name = name.Substring(lastDot + 1);
            }
            return name.Replace("+", "_");
        }

        private static string AccessibilityKeyword(Accessibility accessibility)
        {
            switch (accessibility)
            {
                case Accessibility.Public: return "public ";
                case Accessibility.Internal: return "internal ";
                case Accessibility.Private: return "private ";
                case Accessibility.Protected: return "protected ";
                case Accessibility.ProtectedOrInternal: return "protected internal ";
                case Accessibility.ProtectedAndInternal: return "private protected ";
                default: return string.Empty;
            }
        }

        private static string GetFieldAccessorSuffix(string fieldName)
            => SanitizeIdentifier(fieldName);

        private static string GetGetterName(string fieldName)
            => "__acacia_get_" + GetFieldAccessorSuffix(fieldName);

        private static string GetSetterName(string fieldName)
            => "__acacia_set_" + GetFieldAccessorSuffix(fieldName);

        private static string GetFieldValueExpression(string varName, SerializableFieldInfo field)
        {
            return field.UseAccessor
                ? $"{varName}.{GetGetterName(field.Name)}()"
                : $"{varName}.{field.Name}";
        }

        private static string GetSetFieldStatement(string indent, string varName, SerializableFieldInfo field, string valueExpression)
        {
            if (field.UseAccessor)
                return $"{indent}{varName}.{GetSetterName(field.Name)}({valueExpression});";

            return $"{indent}{varName}.{field.Name} = {valueExpression};";
        }

        private static int GetTypeSize(string typeName)
        {
            switch (typeName)
            {
                case "byte": return 1;
                case "bool": return 1;
                case "short": return 2;
                case "int": return 4;
                case "uint": return 4;
                case "float": return 4;
                case "long": return 8;
                case "ulong": return 8;
                case "double": return 8;
                case "System.Numerics.Vector2": return 8;
                case "System.Numerics.Vector3": return 12;
                case "System.Numerics.Vector4": return 16;
                case "System.Numerics.Quaternion": return 16;
                case "assetRef": return 16;
                case "nodeRef": return 16;
                case "componentRef": return 16;
                default: return 0;
            }
        }

        /// <summary>
        /// The inline serializable fields the managed serializer must still persist:
        /// everything except the fields the weaver backs elsewhere. Every fixed field
        /// — value tags 0..12/14..16 and the asset/node/component references (17/18) — is
        /// woven into a blob-backed property, and every supported dynamic field into a native
        /// DynamicScriptFields-backed property; both live in native ECS storage and
        /// survive an ALC hot-reload there, so persisting them through managed
        /// reflection would fight the authoritative native value.
        /// </summary>
        private static List<SerializableFieldInfo> GetPersistedInlineFields(BehaviourInfo b)
        {
            HashSet<string> wovenNames = new HashSet<string>();
            foreach (FixedNativeFieldInfo field in b.FixedNativeFields)
            {
                wovenNames.Add(field.Name);
            }

            // A woven dynamic field's value lives in native DynamicScriptFields and
            // survives an ALC hot-reload there, so persisting it through the managed
            // serializer would both fail to find a backing field and fight the
            // authoritative native value on restore. Skip it like a fixed field.
            foreach (SerializableFieldInfo field in b.DynamicFields)
            {
                if (IsNativeBackedDynamicField(field))
                    wovenNames.Add(field.Name);
            }

            List<SerializableFieldInfo> persisted = new List<SerializableFieldInfo>();
            foreach (SerializableFieldInfo field in GetInlineSerializableFields(b.SerializableFields))
            {
                if (!field.IsNativeBacked && !wovenNames.Contains(field.Name))
                    persisted.Add(field);
            }

            return persisted;
        }

        private static string SanitizeIdentifier(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length);
            foreach (char ch in value)
            {
                sb.Append(char.IsLetterOrDigit(ch) || ch == '_' ? ch : '_');
            }
            return sb.Length == 0 ? "field" : sb.ToString();
        }

        private static string BuildSerializer(List<BehaviourInfo> behaviours)
        {
            List<BehaviourInfo> serBehaviours = new List<BehaviourInfo>(behaviours);

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.IO;");
            sb.AppendLine("using System.Numerics;");
            sb.AppendLine("using System.Text;");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class GeneratedScriptSerializer");
            sb.AppendLine("    {");
            sb.AppendLine("        internal static bool IsAvailable => true;");
            sb.AppendLine();

            // Register method - wires delegates into ScriptSerializer without reflection
            sb.AppendLine("        internal static void Register()");
            sb.AppendLine("        {");
            sb.AppendLine("            ScriptSerializer.GeneratedSerialize = Serialize;");
            sb.AppendLine("            ScriptSerializer.GeneratedDeserialize = DeserializeFields;");
            sb.AppendLine("            ScriptSerializer.GeneratedTypeName = TypeName;");
            sb.AppendLine("        }");
            sb.AppendLine();

            sb.AppendLine("        internal static string? TypeName(AcaciaScript instance)");
            sb.AppendLine("        {");
            sb.AppendLine("            return instance switch");
            sb.AppendLine("            {");
            foreach (BehaviourInfo b in serBehaviours)
            {
                sb.AppendLine($"                {b.CodeQualifiedName} => \"{b.FullyQualifiedName}\",");
            }
            sb.AppendLine("                _ => null,");
            sb.AppendLine("            };");
            sb.AppendLine("        }");
            sb.AppendLine();

            // WriteField helper
            sb.AppendLine("        private static void WriteField(BinaryWriter writer, string name, Action<BinaryWriter> writeValue)");
            sb.AppendLine("        {");
            sb.AppendLine("            writer.Write(name);");
            sb.AppendLine("            using var tmp = new MemoryStream();");
            sb.AppendLine("            using var tw = new BinaryWriter(tmp);");
            sb.AppendLine("            writeValue(tw);");
            sb.AppendLine("            tw.Flush();");
            sb.AppendLine("            var bytes = tmp.ToArray();");
            sb.AppendLine("            writer.Write(bytes.Length);");
            sb.AppendLine("            writer.Write(bytes);");
            sb.AppendLine("        }");
            sb.AppendLine();

            // SkipFields helper
            sb.AppendLine("        private static void SkipFields(BinaryReader reader, int fieldCount)");
            sb.AppendLine("        {");
            sb.AppendLine("            for (int i = 0; i < fieldCount; i++)");
            sb.AppendLine("            {");
            sb.AppendLine("                reader.ReadString(); // field name");
            sb.AppendLine("                int len = reader.ReadInt32();");
            sb.AppendLine("                if (len > 0) reader.ReadBytes(len);");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();

            // Serialize method
            sb.AppendLine("        internal static void Serialize(AcaciaScript instance, BinaryWriter writer)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (instance)");
            sb.AppendLine("            {");

            for (int i = 0; i < serBehaviours.Count; i++)
            {
                BehaviourInfo b = serBehaviours[i];
                string varName = $"__{i}";
                List<SerializableFieldInfo> inlineFields = GetPersistedInlineFields(b);
                sb.AppendLine($"                case {b.CodeQualifiedName} {varName}:");
                sb.AppendLine($"                    writer.Write(\"{b.FullyQualifiedName}\");");
                sb.AppendLine($"                    writer.Write({inlineFields.Count});");
                foreach (SerializableFieldInfo f in inlineFields)
                {
                    if (IsComplexCategory(f.Category))
                    {
                        EmitComplexWriteCode(sb, "                    ", varName, f);
                    }
                    else
                    {
                        string writeExpr = GetWriteExpression(varName, f);
                        sb.AppendLine($"                    WriteField(writer, \"{f.Name}\", tw => {writeExpr});");
                    }
                }
                sb.AppendLine("                    break;");
            }

            sb.AppendLine("                default:");
            sb.AppendLine("                    throw new InvalidOperationException(\"Script type is missing from the generated serializer.\");");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();

            // DeserializeFields method - called by ScriptSerializer after it reads
            // typeName and fieldCount from the stream and locates the target instance.
            sb.AppendLine("        internal static void DeserializeFields(AcaciaScript instance, BinaryReader reader, int fieldCount)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (instance)");
            sb.AppendLine("            {");

            for (int i = 0; i < serBehaviours.Count; i++)
            {
                BehaviourInfo b = serBehaviours[i];
                string varName = $"__{i}";
                string methodName = $"DeserializeFields_{GetStructSimpleName(b.CodeQualifiedName)}";
                sb.AppendLine($"                case {b.CodeQualifiedName} {varName}:");
                sb.AppendLine($"                    {methodName}({varName}, reader, fieldCount);");
                sb.AppendLine("                    break;");
            }

            sb.AppendLine("                default:");
            sb.AppendLine("                    SkipFields(reader, fieldCount);");
            sb.AppendLine("                    break;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();

            // Per-type deserialize methods
            for (int i = 0; i < serBehaviours.Count; i++)
            {
                BehaviourInfo b = serBehaviours[i];
                string methodName = $"DeserializeFields_{GetStructSimpleName(b.CodeQualifiedName)}";
                List<SerializableFieldInfo> inlineFields = GetPersistedInlineFields(b);

                sb.AppendLine($"        private static void {methodName}({b.CodeQualifiedName} obj, BinaryReader reader, int fieldCount)");
                sb.AppendLine("        {");
                sb.AppendLine("            for (int i = 0; i < fieldCount; i++)");
                sb.AppendLine("            {");
                sb.AppendLine("                var name = reader.ReadString();");
                sb.AppendLine("                int len = reader.ReadInt32();");
                sb.AppendLine("                if (len <= 0) continue;");
                sb.AppendLine("                var bytes = reader.ReadBytes(len);");
                sb.AppendLine("                switch (name)");
                sb.AppendLine("                {");

                foreach (SerializableFieldInfo f in inlineFields)
                {
                    sb.AppendLine($"                    case \"{f.Name}\":");
                    sb.AppendLine("                    {");
                    sb.AppendLine("                        using var ms = new MemoryStream(bytes);");
                    sb.AppendLine("                        using var r = new BinaryReader(ms);");
                    if (IsComplexCategory(f.Category))
                    {
                        EmitComplexReadCode(sb, "                        ", f);
                    }
                    else
                    {
                        string readExpr = GetReadExpression(f);
                        sb.AppendLine(GetSetFieldStatement("                        ", "obj", f, readExpr));
                    }
                    sb.AppendLine("                        break;");
                    sb.AppendLine("                    }");
                }

                sb.AppendLine("                    default:");
                sb.AppendLine("                        break;");
                sb.AppendLine("                }");
                sb.AppendLine("            }");
                sb.AppendLine("        }");
                sb.AppendLine();
            }

            // Generate Write/Read helper methods for each unique [Serializable] type
            var serializableTypes = new Dictionary<string, SerializableTypeInfo>();
            foreach (BehaviourInfo b in serBehaviours)
            {
                CollectSerializableTypes(GetPersistedInlineFields(b), serializableTypes);
            }

            foreach (var kvp in serializableTypes)
            {
                EmitSerializableWriteHelper(sb, kvp.Value, serializableTypes);
                EmitSerializableReadHelper(sb, kvp.Value, serializableTypes);
            }

            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildFieldAccessors(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();

            foreach (BehaviourInfo b in behaviours)
            {
                Dictionary<string, string> fields = new Dictionary<string, string>();
                foreach (FixedNativeFieldInfo field in b.FixedNativeFields)
                {
                    if (!field.UseAccessor)
                        continue;

                    string? typeName = field.AssetRefTypeName ?? field.EnumTypeName ?? field.TypeName;
                    fields[field.Name] = typeName;
                }

                foreach (SerializableFieldInfo field in b.SerializableFields)
                {
                    if (!field.UseAccessor)
                        continue;
                    if (IsNativeBackedDynamicField(field) &&
                        (field.Category == "array" ||
                            field.Category == "list" ||
                            field.Category == "dictionary" ||
                            field.Category == "hashSet"))
                    {
                        continue;
                    }

                    fields[field.Name] = field.TypeName;
                }

                if (fields.Count == 0)
                    continue;

                string namespaceName = GetNamespaceName(b.FullyQualifiedName);
                string className = GetSimpleName(b.FullyQualifiedName);
                if (!string.IsNullOrEmpty(namespaceName))
                {
                    sb.AppendLine($"namespace {namespaceName}");
                    sb.AppendLine("{");
                    sb.AppendLine($"    {b.AccessibilityKeyword}partial class {className}");
                    sb.AppendLine("    {");
                    foreach (var entry in fields)
                    {
                        string suffix = GetFieldAccessorSuffix(entry.Key);
                        sb.AppendLine($"        internal {entry.Value} __acacia_get_{suffix}() => {entry.Key};");
                        sb.AppendLine($"        internal void __acacia_set_{suffix}({entry.Value} value) => {entry.Key} = value;");
                    }
                    sb.AppendLine("    }");
                    sb.AppendLine("}");
                    sb.AppendLine();
                }
                else
                {
                    sb.AppendLine($"{b.AccessibilityKeyword}partial class {className}");
                    sb.AppendLine("{");
                    foreach (var entry in fields)
                    {
                        string suffix = GetFieldAccessorSuffix(entry.Key);
                        sb.AppendLine($"    internal {entry.Value} __acacia_get_{suffix}() => {entry.Key};");
                        sb.AppendLine($"    internal void __acacia_set_{suffix}({entry.Value} value) => {entry.Key} = value;");
                    }
                    sb.AppendLine("}");
                    sb.AppendLine();
                }
            }

            return sb.ToString();
        }

        private static string BuildFieldMetadata(List<BehaviourInfo> behaviours)
        {
            bool hasAttributeMetadata = false;
            foreach (BehaviourInfo b in behaviours)
            {
                foreach (SerializableFieldInfo f in b.SerializableFields)
                {
                    if (f.Attributes.Count > 0)
                    {
                        hasAttributeMetadata = true;
                        break;
                    }
                }
                if (hasAttributeMetadata)
                    break;
            }

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            if (!hasAttributeMetadata)
            {
                return sb.ToString();
            }

            sb.AppendLine("using System.Collections.Generic;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal sealed class FieldAttributeInfo");
            sb.AppendLine("    {");
            sb.AppendLine("        public string Kind { get; }");
            sb.AppendLine("        public Dictionary<string, object> Params { get; }");
            sb.AppendLine("        public FieldAttributeInfo(string kind, Dictionary<string, object> p) { Kind = kind; Params = p; }");
            sb.AppendLine("    }");
            sb.AppendLine();
            sb.AppendLine("    internal static class FieldMetadata");
            sb.AppendLine("    {");
            sb.AppendLine("        public static FieldAttributeInfo[] GetAttributes(string typeName, string fieldName)");
            sb.AppendLine("        {");
            if (hasAttributeMetadata)
            {
                sb.AppendLine("            switch (typeName)");
                sb.AppendLine("            {");

                foreach (BehaviourInfo b in behaviours)
                {
                    // Check if any serializable field on this behaviour has attributes
                    bool hasAnyAttrs = false;
                    foreach (SerializableFieldInfo f in b.SerializableFields)
                    {
                        if (f.Attributes.Count > 0)
                        {
                            hasAnyAttrs = true;
                            break;
                        }
                    }
                    if (!hasAnyAttrs)
                        continue;

                    sb.AppendLine($"                case \"{b.FullyQualifiedName}\":");
                    sb.AppendLine("                    switch (fieldName)");
                    sb.AppendLine("                    {");

                    foreach (SerializableFieldInfo f in b.SerializableFields)
                    {
                        if (f.Attributes.Count == 0)
                            continue;

                        sb.AppendLine($"                        case \"{f.Name}\":");
                        sb.AppendLine("                            return new[] {");

                        foreach (FieldAttributeData attr in f.Attributes)
                        {
                            if (attr.Params.Count == 0)
                            {
                                sb.AppendLine($"                                new FieldAttributeInfo(\"{attr.Kind}\", new Dictionary<string, object>()),");
                            }
                            else
                            {
                                sb.Append($"                                new FieldAttributeInfo(\"{attr.Kind}\", new Dictionary<string, object> {{ ");
                                bool first = true;
                                foreach (var kvp in attr.Params)
                                {
                                    if (!first)
                                        sb.Append(", ");
                                    sb.Append($"[\"{kvp.Key}\"] = {kvp.Value}");
                                    first = false;
                                }
                                sb.AppendLine(" }),");
                            }
                        }

                        sb.AppendLine("                            };");
                    }

                    sb.AppendLine("                    }");
                    sb.AppendLine("                    break;");
                }

                sb.AppendLine("            }");
            }
            sb.AppendLine("            return System.Array.Empty<FieldAttributeInfo>();");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildGeneratedDescriptorManifest(List<BehaviourInfo> behaviours)
        {
            string componentSchemasJson = BuildComponentSchemasJson(behaviours);
            string descriptorManifestJson = BuildDescriptorManifestJson(behaviours);

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class GeneratedDescriptorManifest");
            sb.AppendLine("    {");
            sb.AppendLine($"        internal static string ComponentSchemasJson => {ToCSharpStringLiteral(componentSchemasJson)};");
            sb.AppendLine($"        internal static string DescriptorManifestJson => {ToCSharpStringLiteral(descriptorManifestJson)};");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildBehaviorManifest(List<BehaviourInfo> behaviours)
        {
            string manifestJson = BuildBehaviorManifestJson(behaviours);

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class BehaviorManifest");
            sb.AppendLine("    {");
            sb.AppendLine($"        internal const string Json = {ToCSharpStringLiteral(manifestJson)};");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildBehaviorManifestJson(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"schemaVersion\":1,\"behaviors\":[");
            for (int i = 0; i < behaviours.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                BehaviourInfo behaviour = behaviours[i];
                sb.Append('{');
                AppendJsonProperty(sb, "fullName", behaviour.FullyQualifiedName);
                sb.Append(',');
                AppendJsonProperty(sb, "name", GetSimpleName(behaviour.FullyQualifiedName));
                sb.Append(",\"typeId\":");
                sb.Append(behaviour.TypeId.ToString(CultureInfo.InvariantCulture));
                sb.Append(",\"callbackMask\":");
                sb.Append(behaviour.CallbackMask.ToString(CultureInfo.InvariantCulture));
                sb.Append(',');
                AppendJsonProperty(sb, "dimension", behaviour.Dimension);
                sb.Append('}');
            }
            sb.Append("]}");
            return sb.ToString();
        }

        private static string BuildEcsFieldManifest(List<BehaviourInfo> behaviours)
        {
            string manifestJson = BuildEcsFieldManifestJson(behaviours);

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class EcsFieldManifest");
            sb.AppendLine("    {");
            sb.AppendLine($"        internal const string Json = {ToCSharpStringLiteral(manifestJson)};");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildEcsFieldManifestJson(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"schemaVersion\":4,\"types\":[");
            bool firstType = true;
            foreach (BehaviourInfo behaviour in behaviours)
            {
                if (!firstType)
                    sb.Append(',');
                firstType = false;

                sb.Append('{');
                AppendJsonProperty(sb, "fullName", behaviour.FullyQualifiedName);
                sb.Append(",\"typeId\":");
                sb.Append(behaviour.TypeId.ToString(CultureInfo.InvariantCulture));
                sb.Append(",\"typeAliases\":");
                AppendStringArrayJson(sb, behaviour.TypeAliases);
                sb.Append(",\"fixedFields\":[");
                for (int i = 0; i < behaviour.FixedNativeFields.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    FixedNativeFieldInfo field = behaviour.FixedNativeFields[i];
                    var mapped = GetEcsFixedFieldManifest(field.TypeName);
                    sb.Append('{');
                    AppendJsonProperty(sb, "name", field.Name);
                    sb.Append(',');
                    AppendJsonProperty(sb, "rustType", mapped.RustType);
                    sb.Append(",\"size\":");
                    sb.Append(mapped.Size.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"align\":");
                    sb.Append(mapped.Align.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"typeTag\":");
                    sb.Append(mapped.TypeTag.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"hasInitializer\":");
                    sb.Append(field.HasInitializer ? "true" : "false");
                    sb.Append(",\"defaultValue\":");
                    sb.Append(field.DefaultValueJson);
                    sb.Append(",\"memberPath\":");
                    AppendStringArrayJson(sb, field.MemberPath);
                    sb.Append(",\"aliases\":");
                    AppendStringArrayJson(sb, field.Aliases);
                    sb.Append('}');
                }
                sb.Append("],\"dynamicFields\":[");
                for (int i = 0; i < behaviour.DynamicFields.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    SerializableFieldInfo field = behaviour.DynamicFields[i];
                    var mapped = GetEcsDynamicFieldManifest(field);
                    sb.Append('{');
                    AppendJsonProperty(sb, "name", field.Name);
                    sb.Append(",\"kind\":");
                    sb.Append(mapped.Kind.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"elementTag\":");
                    sb.Append(mapped.ElementTag.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"keyTag\":");
                    sb.Append(mapped.KeyTag.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"valueTag\":");
                    sb.Append(mapped.ValueTag.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"hasInitializer\":");
                    sb.Append(field.HasInitializer ? "true" : "false");
                    sb.Append(",\"defaultValue\":");
                    sb.Append(field.DefaultValueJson ?? GetDefaultValueJson(field));
                    sb.Append(",\"memberPath\":");
                    AppendStringArrayJson(sb, field.MemberPath);
                    sb.Append(",\"aliases\":");
                    AppendStringArrayJson(sb, field.Aliases);
                    sb.Append(",\"elementLayout\":");
                    AppendAggregateLayoutJson(
                        sb,
                        field.ElementCategory,
                        field.ElementSubFields,
                        field.ElementLayoutAliases);
                    sb.Append(",\"keyLayout\":");
                    AppendAggregateLayoutJson(
                        sb,
                        field.KeyCategory,
                        field.KeySubFields,
                        field.KeyLayoutAliases);
                    sb.Append(",\"valueLayout\":");
                    AppendAggregateLayoutJson(
                        sb,
                        field.ValueCategory,
                        field.ValueSubFields,
                        field.ValueLayoutAliases);
                    sb.Append('}');
                }
                sb.Append("],\"aggregateFields\":[");
                for (int i = 0; i < behaviour.AggregateFields.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    AggregateFieldInfo aggregate = behaviour.AggregateFields[i];
                    sb.Append('{');
                    AppendJsonProperty(sb, "name", aggregate.Name);
                    sb.Append(",\"memberPath\":");
                    AppendStringArrayJson(sb, aggregate.MemberPath);
                    sb.Append(",\"aliases\":");
                    AppendStringArrayJson(sb, aggregate.Aliases);
                    sb.Append(',');
                    AppendJsonProperty(sb, "typeName", aggregate.TypeName);
                    sb.Append(",\"isValueType\":");
                    sb.Append(aggregate.IsValueType ? "true" : "false");
                    sb.Append('}');
                }
                sb.Append("]}");
            }
            sb.Append("]}");
            return sb.ToString();
        }

        private static void AppendAggregateLayoutJson(
            StringBuilder sb,
            string? category,
            List<SerializableFieldInfo>? fields,
            IReadOnlyDictionary<string, IReadOnlyList<string>> aliases)
        {
            sb.Append('[');
            if (category == "serializable" && fields != null)
            {
                bool first = true;
                AppendAggregateLayoutLeavesJson(sb, fields, string.Empty, aliases, ref first);
            }
            sb.Append(']');
        }

        private static void AppendAggregateLayoutLeavesJson(
            StringBuilder sb,
            List<SerializableFieldInfo> fields,
            string prefix,
            IReadOnlyDictionary<string, IReadOnlyList<string>> aliases,
            ref bool first)
        {
            foreach (SerializableFieldInfo field in fields)
            {
                string path = prefix.Length == 0 ? field.Name : prefix + "." + field.Name;
                if (field.Category == "serializable" && field.SubFields != null)
                {
                    AppendAggregateLayoutLeavesJson(sb, field.SubFields, path, aliases, ref first);
                    continue;
                }

                if (!first)
                    sb.Append(',');
                first = false;
                sb.Append('{');
                AppendJsonProperty(sb, "path", path);
                sb.Append(",\"tag\":");
                sb.Append(DynamicElementTag(field.Category, field.EnumUnderlyingType)
                    .ToString(CultureInfo.InvariantCulture));
                sb.Append(",\"aliases\":");
                AppendStringArrayJson(
                    sb,
                    aliases.TryGetValue(path, out IReadOnlyList<string>? leafAliases)
                        ? leafAliases
                        : Array.Empty<string>());
                sb.Append('}');
            }
        }

        private static string BuildComponentSchemasJson(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append('[');
            for (int i = 0; i < behaviours.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                BehaviourInfo behaviour = behaviours[i];
                sb.Append('{');
                AppendJsonProperty(sb, "name", GetSimpleName(behaviour.FullyQualifiedName));
                sb.Append(',');
                AppendJsonProperty(sb, "namespace", GetNamespaceName(behaviour.FullyQualifiedName));
                sb.Append(',');
                AppendJsonProperty(sb, "base_class", "AcaciaScript");
                sb.Append(",\"fields\":");
                AppendComponentSchemaFieldsJson(sb, behaviour.SerializableFields);
                sb.Append(",\"requires\":");
                AppendStringArrayJson(sb, behaviour.RequiredComponentNames);
                sb.Append('}');
            }
            sb.Append(']');
            return sb.ToString();
        }

        private static string BuildDescriptorManifestJson(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"schemaVersion\":1,\"components\":[");
            for (int i = 0; i < behaviours.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                BehaviourInfo behaviour = behaviours[i];
                string key = ScriptDescriptorKey(behaviour.FullyQualifiedName);
                sb.Append('{');
                AppendJsonProperty(sb, "id", DescriptorIdForKey(key));
                sb.Append(',');
                AppendJsonProperty(sb, "key", key);
                sb.Append(',');
                AppendJsonProperty(sb, "name", GetSimpleName(behaviour.FullyQualifiedName));
                sb.Append(',');
                AppendJsonProperty(sb, "displayName", GetSimpleName(behaviour.FullyQualifiedName));
                sb.Append(",\"category\":\"scripting\"");
                sb.Append(",\"classification\":{\"authoring\":true,\"runtimeOnly\":false,\"hidden\":false,\"serializable\":true,\"scriptVisible\":true}");
                sb.Append(",\"required\":");
                AppendRequiredDescriptorRefsJson(sb, behaviour.RequiredComponentNames);
                sb.Append(",\"fields\":");
                AppendDescriptorFieldsJson(sb, behaviour.SerializableFields);
                sb.Append('}');
            }
            sb.Append("]}");
            return sb.ToString();
        }

        private static void AppendComponentSchemaFieldsJson(StringBuilder sb, List<SerializableFieldInfo> fields)
        {
            List<SerializableFieldInfo> inlineFields = GetInlineSerializableFields(fields);
            sb.Append('[');
            for (int i = 0; i < inlineFields.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                SerializableFieldInfo field = inlineFields[i];
                string? descriptorDefault = field.IsNativeBacked
                    ? field.DescriptorDefaultValueJson
                    : GetDefaultValueJson(field);
                sb.Append('{');
                AppendJsonProperty(sb, "name", field.Name);
                sb.Append(",\"field_type\":");
                sb.Append(GetComponentSchemaFieldTypeJson(field));
                sb.Append(",\"default_value\":");
                sb.Append(descriptorDefault ?? "null");
                sb.Append(",\"native_default\":");
                sb.Append(field.IsNativeBacked ? "true" : "false");
                sb.Append(",\"attributes\":");
                AppendSchemaAttributesJson(sb, field.Attributes);
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static void AppendDescriptorFieldsJson(StringBuilder sb, List<SerializableFieldInfo> fields)
        {
            List<SerializableFieldInfo> inlineFields = GetInlineSerializableFields(fields);
            sb.Append('[');
            for (int i = 0; i < inlineFields.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                SerializableFieldInfo field = inlineFields[i];
                bool hidden = HasFieldAttribute(field, "HideInInspector");
                string? descriptorDefault = field.IsNativeBacked
                    ? field.DescriptorDefaultValueJson
                    : GetDefaultValueJson(field);
                sb.Append('{');
                AppendJsonProperty(sb, "name", field.Name);
                sb.Append(',');
                AppendJsonProperty(sb, "displayName", DisplayNameFromField(field.Name));
                sb.Append(",\"ty\":");
                sb.Append(GetDescriptorFieldTypeJson(field));
                if (descriptorDefault != null)
                {
                    sb.Append(",\"defaultValue\":");
                    sb.Append(descriptorDefault);
                }
                sb.Append(",\"attributes\":");
                AppendDescriptorAttributesJson(sb, field.Attributes);
                sb.Append(",\"visibility\":{\"serializable\":true,\"editorVisible\":");
                sb.Append(hidden ? "false" : "true");
                sb.Append(",\"scriptVisible\":true}");
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static string GetComponentSchemaFieldTypeJson(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "float":
                case "double":
                    return "\"Float\"";
                case "int":
                case "long":
                case "short":
                case "ushort":
                case "uint":
                case "sbyte":
                    return "\"Int\"";
                case "bool":
                    return "\"Bool\"";
                case "byte":
                    return "\"U8\"";
                case "ulong":
                    return "\"U64\"";
                case "string":
                    return "\"String\"";
                case "Vector2":
                    return "\"Vec2\"";
                case "Vector3":
                    return "\"Vec3\"";
                case "Vector4":
                    return "\"Vec4\"";
                case "Quaternion":
                    return "\"Quat\"";
                case "Color":
                case "Color32":
                    return "\"Color\"";
                case "enum":
                    return "{\"Enum\":" + JsonStringArray(field.EnumVariants) + "}";
                case "data":
                    return "{\"AssetRef\":\"AcaciaData\"}";
                case "assetRef":
                    return "{\"AssetRef\":" + JsonString(field.AssetTypeDisplayName ?? field.AssetTypeName ?? "Asset") + "}";
                case "assetRefBare":
                    return "{\"AssetRef\":" + JsonString(GetSimpleName(field.TypeName)) + "}";
                case "nodeRef":
                    return "\"EntityRef\"";
                case "componentRef":
                    return "{\"ComponentRef\":" + DescriptorRefJson(
                        field.ComponentTypeDescriptorKey
                            ?? throw new InvalidOperationException(
                                "Component reference is missing its descriptor key: " + field.TypeName)) + "}";
                default:
                    return "\"String\"";
            }
        }

        private static string GetDescriptorFieldTypeJson(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "float":
                    return "{\"kind\":\"f32\"}";
                case "double":
                    return "{\"kind\":\"f64\"}";
                case "int":
                case "short":
                case "sbyte":
                    return "{\"kind\":\"i32\"}";
                case "long":
                    return "{\"kind\":\"i64\"}";
                case "uint":
                case "ushort":
                case "byte":
                    return "{\"kind\":\"u32\"}";
                case "ulong":
                    return "{\"kind\":\"u64\"}";
                case "bool":
                    return "{\"kind\":\"bool\"}";
                case "string":
                    return "{\"kind\":\"string\"}";
                case "Vector2":
                    return "{\"kind\":\"vec2\"}";
                case "Vector3":
                    return "{\"kind\":\"vec3\"}";
                case "Vector4":
                    return "{\"kind\":\"vec4\"}";
                case "Quaternion":
                    return "{\"kind\":\"quat\"}";
                case "Color":
                case "Color32":
                    return "{\"kind\":\"color\"}";
                case "enum":
                    return "{\"kind\":\"enum\",\"variants\":" + JsonStringArray(field.EnumVariants) + "}";
                case "array":
                case "list":
                case "hashSet":
                    return "{\"kind\":\"array\",\"element\":" + GetDescriptorElementTypeJson(
                        field.ElementCategory,
                        field.ElementTypeName,
                        field.ElementComponentTypeDescriptorKey,
                        field.ElementEnumVariants) + "}";
                case "dictionary":
                    return GetDescriptorDictionaryTypeJson(field);
                case "serializable":
                    return "{\"kind\":\"table\",\"fields\":" + BuildNestedDescriptorFieldsJson(field.SubFields) + "}";
                case "data":
                {
                    string dataKey = GetSimpleName(field.TypeName);
                    if (!string.IsNullOrEmpty(dataKey))
                        return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                            JsonString(DescriptorIdForKey(dataKey)) + ",\"key\":" + JsonString(dataKey) + "}}";
                    return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                }
                case "assetRef":
                {
                    string key = field.AssetTypeDisplayName ?? string.Empty;
                    if (key.Length > 0)
                        return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                            JsonString(DescriptorIdForKey(key)) + ",\"key\":" + JsonString(key) + "}}";
                    return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                }
                case "assetRefBare":
                {
                    string bareKey = GetSimpleName(field.TypeName);
                    if (!string.IsNullOrEmpty(bareKey))
                        return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                            JsonString(DescriptorIdForKey(bareKey)) + ",\"key\":" + JsonString(bareKey) + "}}";
                    return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                }
                case "nodeRef":
                    return "{\"kind\":\"entityRef\"}";
                case "componentRef":
                    return "{\"kind\":\"componentRef\",\"component_type\":" + DescriptorRefJson(
                        field.ComponentTypeDescriptorKey
                            ?? throw new InvalidOperationException(
                                "Component reference is missing its descriptor key: " + field.TypeName)) + "}";
                default:
                    return "{\"kind\":\"string\"}";
            }
        }

        private static string GetDescriptorElementTypeJson(
            string? category,
            string? typeName,
            string? componentTypeDescriptorKey,
            IReadOnlyList<string>? enumVariants = null)
        {
            SerializableFieldInfo pseudo = new SerializableFieldInfo(
                "element",
                typeName ?? "string",
                category ?? "string",
                enumVariants: enumVariants?.ToList(),
                componentTypeDescriptorKey: componentTypeDescriptorKey);
            return GetDescriptorFieldTypeJson(pseudo);
        }

        private static string GetDescriptorDictionaryTypeJson(SerializableFieldInfo field)
        {
            string visibility =
                "{\"serializable\":true,\"editorVisible\":true,\"scriptVisible\":true}";
            string keyType = GetDescriptorElementTypeJson(
                field.KeyCategory,
                field.KeyTypeName,
                componentTypeDescriptorKey: null,
                enumVariants: field.KeyEnumVariants);
            string valueType = GetDescriptorElementTypeJson(
                field.ValueCategory,
                field.ValueTypeName,
                field.ValueComponentTypeDescriptorKey,
                field.ValueEnumVariants);
            return "{\"kind\":\"array\",\"element\":{\"kind\":\"table\",\"fields\":[" +
                "{\"name\":\"Key\",\"displayName\":\"Key\",\"ty\":" + keyType +
                ",\"visibility\":" + visibility + "}," +
                "{\"name\":\"Value\",\"displayName\":\"Value\",\"ty\":" + valueType +
                ",\"visibility\":" + visibility + "}]}}";
        }

        private static string BuildNestedDescriptorFieldsJson(List<SerializableFieldInfo>? fields)
        {
            if (fields == null)
                return "[]";

            StringBuilder sb = new StringBuilder();
            AppendDescriptorFieldsJson(sb, fields);
            return sb.ToString();
        }

        private static string GetDefaultValueJson(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "float":
                case "double":
                    return "0.0";
                case "int":
                case "long":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "byte":
                case "sbyte":
                    return "0";
                case "bool":
                    return "false";
                case "string":
                case "array":
                case "list":
                case "dictionary":
                case "data":
                case "assetRefBare":
                case "nodeRef":
                case "componentRef":
                case "serializable":
                    return "null";
                case "char":
                    return "0";
                case "Vector2":
                    return "[0.0,0.0]";
                case "Vector3":
                    return "[0.0,0.0,0.0]";
                case "Vector4":
                case "Color":
                case "Color32":
                case "Quaternion":
                    return "[0.0,0.0,0.0,0.0]";
                default:
                    return "null";
            }
        }

        private static void AppendSchemaAttributesJson(StringBuilder sb, List<FieldAttributeData> attributes)
        {
            sb.Append('[');
            for (int i = 0; i < attributes.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                FieldAttributeData attribute = attributes[i];
                sb.Append('{');
                AppendJsonProperty(sb, "kind", SchemaAttributeKind(attribute.Kind));
                foreach (var kvp in attribute.Params)
                {
                    sb.Append(',');
                    AppendJsonPropertyName(sb, SchemaAttributeParameterName(kvp.Key));
                    sb.Append(CSharpLiteralToJson(kvp.Value));
                }
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static void AppendDescriptorAttributesJson(StringBuilder sb, List<FieldAttributeData> attributes)
        {
            sb.Append('[');
            for (int i = 0; i < attributes.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                FieldAttributeData attribute = attributes[i];
                sb.Append('{');
                AppendJsonProperty(sb, "name", attribute.Kind);
                sb.Append(",\"arguments\":");
                if (attribute.Params.Count == 0)
                {
                    sb.Append("null");
                }
                else
                {
                    sb.Append('{');
                    bool first = true;
                    foreach (var kvp in attribute.Params)
                    {
                        if (!first)
                            sb.Append(',');
                        AppendJsonPropertyName(sb, DescriptorAttributeParameterName(kvp.Key));
                        sb.Append(CSharpLiteralToJson(kvp.Value));
                        first = false;
                    }
                    sb.Append('}');
                }
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static void AppendRequiredDescriptorRefsJson(StringBuilder sb, List<string> requiredComponentNames)
        {
            sb.Append('[');
            for (int i = 0; i < requiredComponentNames.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                string key = DefaultDescriptorKeyForComponent(requiredComponentNames[i]);
                sb.Append('{');
                AppendJsonProperty(sb, "id", DescriptorIdForKey(key));
                sb.Append(',');
                AppendJsonProperty(sb, "key", key);
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static string DescriptorRefJson(string key)
        {
            return "{\"id\":" + JsonString(DescriptorIdForKey(key)) +
                ",\"key\":" + JsonString(key) + "}";
        }

        private static void AppendStringArrayJson(StringBuilder sb, IReadOnlyList<string> values)
        {
            sb.Append('[');
            for (int i = 0; i < values.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                sb.Append(JsonString(values[i]));
            }
            sb.Append(']');
        }

        private static string ScriptDescriptorKey(string fullyQualifiedName)
        {
            return "script://GameAssembly/" + fullyQualifiedName;
        }

        private static string DefaultDescriptorKeyForComponent(string name)
        {
            switch (name)
            {
                case "Transform3D":
                    return "acacia.core.Transform3D";
                case "Transform2D":
                    return "acacia.core.Transform2D";
                case "Camera3D":
                    return "acacia.render3d.Camera3D";
                case "MeshFilter3D":
                    return "acacia.render3d.MeshFilter3D";
                case "MeshRenderer3D":
                    return "acacia.render3d.MeshRenderer3D";
                case "SkinnedMeshRenderer3D":
                    return "acacia.render3d.SkinnedMeshRenderer3D";
                case "BillboardRenderer3D":
                    return "acacia.render3d.BillboardRenderer3D";
                case "Decal3D":
                    return "acacia.render3d.Decal3D";
                case "ParticleSystem3D":
                case "ParticleSystemRenderer3D":
                    return "acacia.particles3d.ParticleSystem3D";
                case "ParticleSystem2D":
                    return "acacia.particles2d.ParticleSystem2D";
                case "DirectionalLight3D":
                    return "acacia.render3d.DirectionalLight3D";
                case "PointLight3D":
                    return "acacia.render3d.PointLight3D";
                case "SpotLight3D":
                    return "acacia.render3d.SpotLight3D";
                case "LineRenderer3D":
                    return "acacia.render3d.LineRenderer3D";
                case "TrailRenderer3D":
                    return "acacia.render3d.TrailRenderer3D";
                case "Animator3D":
                    return "acacia.animation.Animator3D";
                case "Camera2D":
                    return "acacia.render2d.Camera2D";
                case "SpriteRenderer2D":
                    return "acacia.render2d.SpriteRenderer2D";
                case "Animator2D":
                    return "acacia.render2d.Animator2D";
                case "Cloth3D":
                    return "acacia.cloth.Cloth3D";
                case "BoxCollider3D":
                case "SphereCollider3D":
                case "CapsuleCollider3D":
                case "CylinderCollider3D":
                case "ConeCollider3D":
                case "MeshCollider3D":
                case "HeightfieldCollider3D":
                case "Collider3D":
                    return "acacia.physics3d.Collider3D";
                case "Rigidbody3D":
                    return "acacia.physics3d.Rigidbody3D";
                case "CharacterController3D":
                    return "acacia.physics3d.CharacterController3D";
                case "Rigidbody2D":
                    return "acacia.physics2d.Rigidbody2D";
                case "CircleCollider2D":
                case "BoxCollider2D":
                case "CapsuleCollider2D":
                case "PolygonCollider2D":
                case "EdgeCollider2D":
                case "Collider2D":
                    return "acacia.physics2d.Collider2D";
                case "CharacterController2D":
                    return "acacia.physics2d.CharacterController2D";
                case "Layers2D":
                    return "acacia.physics2d.Layers2D";
                case "PointLight2D":
                    return "acacia.render2d.PointLight2D";
                case "DirectionalLight2D":
                    return "acacia.render2d.DirectionalLight2D";
                case "AmbientLight2D":
                    return "acacia.render2d.AmbientLight2D";
                case "ShadowCaster2D":
                    return "acacia.render2d.ShadowCaster2D";
                case "AudioSource3D":
                    return "acacia.audio.AudioSource3D";
                case "AudioListener3D":
                    return "acacia.audio.AudioListener3D";
                case "AudioSource2D":
                    return "acacia.audio.AudioSource2D";
                case "AudioListener2D":
                    return "acacia.audio.AudioListener2D";
                case "UICanvas":
                    return "acacia.ui.Canvas";
                case "NavMeshAgent3D":
                    return "acacia.navigation3d.NavMeshAgent";
                case "NavMeshSurface3D":
                    return "acacia.navigation3d.NavMeshSurface";
                case "NavMeshObstacle3D":
                    return "acacia.navigation3d.NavMeshObstacle";
                default:
                    if (name.Contains("://") || name.StartsWith("acacia.", StringComparison.Ordinal))
                        return name;
                    return "acacia.component." + name;
            }
        }

        private static string DescriptorIdForKey(string key)
        {
            byte[] namespaceBytes = new byte[]
            {
                0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
                0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8
            };
            byte[] nameBytes = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
            byte[] input = new byte[namespaceBytes.Length + nameBytes.Length];
            Buffer.BlockCopy(namespaceBytes, 0, input, 0, namespaceBytes.Length);
            Buffer.BlockCopy(nameBytes, 0, input, namespaceBytes.Length, nameBytes.Length);

            byte[] hash;
            using (SHA1 sha1 = SHA1.Create())
            {
                hash = sha1.ComputeHash(input);
            }

            hash[6] = (byte)((hash[6] & 0x0F) | 0x50);
            hash[8] = (byte)((hash[8] & 0x3F) | 0x80);
            return FormatUuid(hash);
        }

        private static string FormatUuid(byte[] bytes)
        {
            StringBuilder sb = new StringBuilder(36);
            for (int i = 0; i < 16; i++)
            {
                if (i == 4 || i == 6 || i == 8 || i == 10)
                    sb.Append('-');
                sb.Append(bytes[i].ToString("x2", CultureInfo.InvariantCulture));
            }
            return sb.ToString();
        }

        private static bool HasFieldAttribute(SerializableFieldInfo field, string kind)
        {
            foreach (FieldAttributeData attribute in field.Attributes)
            {
                if (attribute.Kind == kind)
                    return true;
            }
            return false;
        }

        private static string SchemaAttributeKind(string kind)
        {
            return kind == "AssetReference" ? "FilePath" : kind;
        }

        private static string SchemaAttributeParameterName(string name)
        {
            switch (name)
            {
                case "displayName": return "display_name";
                case "minLines": return "min_lines";
                case "maxLines": return "max_lines";
                case "showAlpha": return "show_alpha";
                case "conditionField": return "field";
                case "assetType": return "filter";
                default: return name;
            }
        }

        private static string DescriptorAttributeParameterName(string name)
        {
            switch (name)
            {
                case "displayName": return "displayName";
                case "minLines": return "minLines";
                case "maxLines": return "maxLines";
                case "showAlpha": return "showAlpha";
                case "conditionField": return "field";
                case "assetType": return "assetType";
                default: return name;
            }
        }

        private static string CSharpLiteralToJson(string literal)
        {
            string value = literal.Trim();
            if (value.StartsWith("\"", StringComparison.Ordinal))
                return value;
            if (value == "true" || value == "false" || value == "null")
                return value;
            if (value.StartsWith("(byte)", StringComparison.Ordinal))
                value = value.Substring("(byte)".Length);
            if (value.EndsWith("f", StringComparison.OrdinalIgnoreCase)
                || value.EndsWith("d", StringComparison.OrdinalIgnoreCase)
                || value.EndsWith("L", StringComparison.Ordinal))
                value = value.Substring(0, value.Length - 1);
            return value;
        }

        private static void AppendJsonProperty(StringBuilder sb, string name, string value)
        {
            AppendJsonPropertyName(sb, name);
            sb.Append(JsonString(value));
        }

        private static void AppendJsonPropertyName(StringBuilder sb, string name)
        {
            sb.Append(JsonString(name));
            sb.Append(':');
        }

        private static string JsonStringArray(IEnumerable<string> values)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append('[');
            bool first = true;
            foreach (string value in values)
            {
                if (!first)
                    sb.Append(',');
                sb.Append(JsonString(value));
                first = false;
            }
            sb.Append(']');
            return sb.ToString();
        }

        private static string JsonString(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length + 2);
            sb.Append('"');
            foreach (char ch in value)
            {
                switch (ch)
                {
                    case '\\': sb.Append("\\\\"); break;
                    case '"': sb.Append("\\\""); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\t': sb.Append("\\t"); break;
                    default:
                        if (char.IsControl(ch))
                        {
                            sb.Append("\\u");
                            sb.Append(((int)ch).ToString("x4", CultureInfo.InvariantCulture));
                        }
                        else
                        {
                            sb.Append(ch);
                        }
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        private static string ToCSharpStringLiteral(string value)
        {
            return "@\"" + value.Replace("\"", "\"\"") + "\"";
        }

        private static string GetSimpleName(string fullyQualifiedName)
        {
            int lastDot = fullyQualifiedName.LastIndexOf('.');
            return lastDot >= 0 ? fullyQualifiedName.Substring(lastDot + 1) : fullyQualifiedName;
        }

        private static string GetNamespaceName(string fullyQualifiedName)
        {
            int lastDot = fullyQualifiedName.LastIndexOf('.');
            return lastDot >= 0 ? fullyQualifiedName.Substring(0, lastDot) : string.Empty;
        }

        private static string DisplayNameFromField(string name)
        {
            if (string.IsNullOrEmpty(name))
                return name;

            StringBuilder sb = new StringBuilder();
            bool previousWasLower = false;
            foreach (char ch in name)
            {
                if (ch == '_' || ch == '-')
                {
                    if (sb.Length > 0 && sb[sb.Length - 1] != ' ')
                        sb.Append(' ');
                    previousWasLower = false;
                    continue;
                }

                if (char.IsUpper(ch) && previousWasLower)
                    sb.Append(' ');
                sb.Append(ch);
                previousWasLower = char.IsLower(ch) || char.IsDigit(ch);
            }

            if (sb.Length == 0)
                return name;

            sb[0] = char.ToUpperInvariant(sb[0]);
            return sb.ToString();
        }

        private static string SanitizeTypeName(string codeTypeName)
        {
            string name = codeTypeName;
            if (name.StartsWith("global::"))
                name = name.Substring("global::".Length);
            return name.Replace(".", "_").Replace("+", "_").Replace("<", "_").Replace(">", "_").Replace(",", "_").Replace(" ", "");
        }

        private static void CollectSerializableTypes(List<SerializableFieldInfo> fields, Dictionary<string, SerializableTypeInfo> collected)
        {
            foreach (var f in fields)
            {
                if (f.Category == "serializable" && f.SubFields != null)
                {
                    if (!collected.ContainsKey(f.TypeName))
                    {
                        collected[f.TypeName] = new SerializableTypeInfo(f.TypeName, f.SubFields);
                        // Recurse into sub-fields
                        CollectSerializableTypes(f.SubFields, collected);
                    }
                }
                // Also check element/key/value sub-fields for collections
                if (f.ElementCategory == "serializable" && f.ElementSubFields != null && f.ElementTypeName != null)
                {
                    if (!collected.ContainsKey(f.ElementTypeName))
                    {
                        collected[f.ElementTypeName] = new SerializableTypeInfo(f.ElementTypeName, f.ElementSubFields);
                        CollectSerializableTypes(f.ElementSubFields, collected);
                    }
                }
                if (f.KeyCategory == "serializable" && f.KeySubFields != null && f.KeyTypeName != null)
                {
                    if (!collected.ContainsKey(f.KeyTypeName))
                    {
                        collected[f.KeyTypeName] = new SerializableTypeInfo(f.KeyTypeName, f.KeySubFields);
                        CollectSerializableTypes(f.KeySubFields, collected);
                    }
                }
                if (f.ValueCategory == "serializable" && f.ValueSubFields != null && f.ValueTypeName != null)
                {
                    if (!collected.ContainsKey(f.ValueTypeName))
                    {
                        collected[f.ValueTypeName] = new SerializableTypeInfo(f.ValueTypeName, f.ValueSubFields);
                        CollectSerializableTypes(f.ValueSubFields, collected);
                    }
                }
            }
        }

        private static void EmitSerializableWriteHelper(StringBuilder sb, SerializableTypeInfo typeInfo, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            string safeName = SanitizeTypeName(typeInfo.CodeTypeName);
            bool isStruct = !typeInfo.CodeTypeName.Contains("?"); // approximate; structs are non-nullable by default
            sb.AppendLine($"        private static void WriteSerializable_{safeName}(BinaryWriter tw, {typeInfo.CodeTypeName}? value)");
            sb.AppendLine("        {");
            sb.AppendLine("            if (value == null) { tw.Write(false); return; }");
            sb.AppendLine("            tw.Write(true);");
            sb.AppendLine($"            tw.Write({typeInfo.SubFields.Count});");
            foreach (var sf in typeInfo.SubFields)
            {
                sb.AppendLine($"            tw.Write(\"{sf.Name}\");");
                EmitSerializableSubFieldWrite(sb, "            ", "value", sf, allTypes);
            }
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static void EmitSerializableSubFieldWrite(StringBuilder sb, string indent, string varName, SerializableFieldInfo f, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (f.Category == "serializable")
            {
                string safeName = SanitizeTypeName(f.TypeName);
                sb.AppendLine($"{indent}WriteSerializable_{safeName}(tw, {varName}.{f.Name});");
            }
            else if (f.Category == "array")
            {
                string elemWrite = GetElementWriteExpressionForSub($"__arr[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __arr = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__arr == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__arr.Length);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __arr.Length; __i++)");
                sb.AppendLine($"{indent}        {elemWrite};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "list")
            {
                string elemWrite = GetElementWriteExpressionForSub($"__lst[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __lst = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__lst == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__lst.Count);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __lst.Count; __i++)");
                sb.AppendLine($"{indent}        {elemWrite};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "dictionary")
            {
                string keyWrite = GetElementWriteExpressionForSub("__kv.Key", f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType, allTypes);
                string valWrite = GetElementWriteExpressionForSub("__kv.Value", f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __d = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__d == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__d.Count);");
                sb.AppendLine($"{indent}    foreach (var __kv in __d) {{");
                sb.AppendLine($"{indent}        {keyWrite};");
                sb.AppendLine($"{indent}        {valWrite};");
                sb.AppendLine($"{indent}    }}");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "data")
            {
                sb.AppendLine($"{indent}{{ var __d = {varName}.{f.Name} as Acacia.Engine.AcaciaData; var __id = __d?.Id.ToString() ?? \"\"; var __bytes = Encoding.UTF8.GetBytes(__id); tw.Write(__bytes.Length); tw.Write(__bytes); }}");
            }
            else
            {
                // Simple value - use element write expression
                string writeExpr = GetElementWriteExpression($"{varName}.{f.Name}", f.Category, f.TypeName, f.EnumUnderlyingType);
                sb.AppendLine($"{indent}{writeExpr};");
            }
        }

        private static string GetElementWriteExpressionForSub(string varExpr, string? category, string? typeName, string? enumUnderlyingType, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (category == "serializable" && typeName != null)
            {
                string safeName = SanitizeTypeName(typeName);
                return $"WriteSerializable_{safeName}(tw, {varExpr})";
            }
            return GetElementWriteExpression(varExpr, category, typeName, enumUnderlyingType);
        }

        private static void EmitSerializableReadHelper(StringBuilder sb, SerializableTypeInfo typeInfo, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            string safeName = SanitizeTypeName(typeInfo.CodeTypeName);
            sb.AppendLine($"        private static {typeInfo.CodeTypeName}? ReadSerializable_{safeName}(BinaryReader r)");
            sb.AppendLine("        {");
            sb.AppendLine("            bool __isNotNull = r.ReadBoolean();");
            sb.AppendLine("            if (!__isNotNull) return null;");
            sb.AppendLine($"            var __obj = new {typeInfo.CodeTypeName}();");
            sb.AppendLine("            int __fc = r.ReadInt32();");
            sb.AppendLine("            for (int __fi = 0; __fi < __fc; __fi++)");
            sb.AppendLine("            {");
            sb.AppendLine("                string __fn = r.ReadString();");
            sb.AppendLine("                switch (__fn)");
            sb.AppendLine("                {");
            foreach (var sf in typeInfo.SubFields)
            {
                sb.AppendLine($"                    case \"{sf.Name}\":");
                EmitSerializableSubFieldRead(sb, "                        ", "__obj", sf, allTypes);
                sb.AppendLine("                        break;");
            }
            sb.AppendLine("                    default: break;");
            sb.AppendLine("                }");
            sb.AppendLine("            }");
            sb.AppendLine("            return __obj;");
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static void EmitSerializableSubFieldRead(StringBuilder sb, string indent, string varName, SerializableFieldInfo f, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (f.Category == "serializable")
            {
                string safeName = SanitizeTypeName(f.TypeName);
                sb.AppendLine($"{indent}{varName}.{f.Name} = ReadSerializable_{safeName}(r);");
            }
            else if (f.Category == "array")
            {
                string elemRead = GetElementReadExpressionForSub(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new {f.ElementTypeName}[__c];");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                sb.AppendLine($"{indent}        {varName}.{f.Name}[__i] = {elemRead};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "list")
            {
                string elemRead = GetElementReadExpressionForSub(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new System.Collections.Generic.List<{f.ElementTypeName}>(__c);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                sb.AppendLine($"{indent}        {varName}.{f.Name}.Add({elemRead});");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "dictionary")
            {
                string keyRead = GetElementReadExpressionForSub(f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType, allTypes);
                string valRead = GetElementReadExpressionForSub(f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new System.Collections.Generic.Dictionary<{f.KeyTypeName}, {f.ValueTypeName}>(__c);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++) {{");
                sb.AppendLine($"{indent}        var __k = {keyRead};");
                sb.AppendLine($"{indent}        var __v = {valRead};");
                sb.AppendLine($"{indent}        {varName}.{f.Name}[__k] = __v;");
                sb.AppendLine($"{indent}    }}");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "data")
            {
                sb.AppendLine($"{indent}{{ int __blen = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__blen <= 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
                sb.AppendLine($"{indent}    var __assetRef = Acacia.Engine.AssetRef<{f.TypeName}>.From(Acacia.Engine.AssetId.Parse(__aid));");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset) ? __asset : null;");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else
            {
                // Simple value
                string readExpr = GetElementReadExpression(f.Category, f.TypeName, f.EnumUnderlyingType);
                sb.AppendLine(GetSetFieldStatement(indent, varName, f, readExpr));
            }
        }

        private static string GetElementReadExpressionForSub(string? category, string? typeName, string? enumUnderlyingType, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (category == "serializable" && typeName != null)
            {
                string safeName = SanitizeTypeName(typeName);
                return $"ReadSerializable_{safeName}(r)";
            }
            return GetElementReadExpression(category, typeName, enumUnderlyingType);
        }

        /// <summary>
        /// Returns fields that can be serialized by the generated code.
        /// All classified field categories are now supported, including [Serializable] types.
        /// </summary>
        private static List<SerializableFieldInfo> GetInlineSerializableFields(List<SerializableFieldInfo> fields)
        {
            List<SerializableFieldInfo> result = new List<SerializableFieldInfo>();
            foreach (SerializableFieldInfo f in fields)
            {
                result.Add(f);
            }
            return result;
        }

        private static bool IsComplexCategory(string category)
        {
            return category == "array" || category == "list" || category == "dictionary" || category == "data" || category == "serializable"
                || category == "nodeRef" || category == "componentRef" || category == "assetRefBare";
        }

        private static string GetWriteExpression(string varName, SerializableFieldInfo f)
        {
            string valueExpr = GetFieldValueExpression(varName, f);
            switch (f.Category)
            {
                case "int":
                case "float":
                case "double":
                case "bool":
                case "long":
                case "byte":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                    return $"tw.Write({valueExpr})";
                case "sbyte":
                    return $"tw.Write({valueExpr})";
                case "char":
                    return $"tw.Write((ushort){valueExpr})";
                case "string":
                    return $"{{ var s = {valueExpr}; if (s == null) {{ tw.Write(-1); }} else {{ var sb = Encoding.UTF8.GetBytes(s); tw.Write(sb.Length); tw.Write(sb); }} }}";
                case "Vector2":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); }}";
                case "Vector3":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); }}";
                case "Vector4":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); tw.Write(v.W); }}";
                case "Quaternion":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); tw.Write(v.W); }}";
                case "Matrix4x4":
                    return $"{{ var m = {valueExpr}; tw.Write(m.M11); tw.Write(m.M12); tw.Write(m.M13); tw.Write(m.M14); tw.Write(m.M21); tw.Write(m.M22); tw.Write(m.M23); tw.Write(m.M24); tw.Write(m.M31); tw.Write(m.M32); tw.Write(m.M33); tw.Write(m.M34); tw.Write(m.M41); tw.Write(m.M42); tw.Write(m.M43); tw.Write(m.M44); }}";
                case "Color":
                    return $"{{ var v = {valueExpr}; tw.Write(v.R); tw.Write(v.G); tw.Write(v.B); tw.Write(v.A); }}";
                case "Color32":
                    return $"{{ var v = {valueExpr}; tw.Write(v.R); tw.Write(v.G); tw.Write(v.B); tw.Write(v.A); }}";
                case "Rect":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Width); tw.Write(v.Height); }}";
                case "RangeInt":
                    return $"{{ var v = {valueExpr}; tw.Write(v.Start); tw.Write(v.Length); }}";
                case "enum":
                    return GetEnumWriteExpression(varName, f);
                case "assetRef":
                    return $"{{ var __assetId = {valueExpr}.Id.ToString(); var __bytes = Encoding.UTF8.GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}";
                default:
                    return $"{{ }}";
            }
        }

        private static string GetEnumWriteExpression(string varName, SerializableFieldInfo f)
        {
            string valueExpr = GetFieldValueExpression(varName, f);
            switch (f.EnumUnderlyingType)
            {
                case "System.Byte": return $"tw.Write((byte){valueExpr})";
                case "System.SByte": return $"tw.Write((sbyte){valueExpr})";
                case "System.Int16": return $"tw.Write((short){valueExpr})";
                case "System.UInt16": return $"tw.Write((ushort){valueExpr})";
                case "System.Int32": return $"tw.Write((int){valueExpr})";
                case "System.UInt32": return $"tw.Write((uint){valueExpr})";
                case "System.Int64": return $"tw.Write((long){valueExpr})";
                case "System.UInt64": return $"tw.Write((ulong){valueExpr})";
                default: return $"tw.Write((int){valueExpr})";
            }
        }

        private static string GetReadExpression(SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "int": return "r.ReadInt32()";
                case "float": return "r.ReadSingle()";
                case "double": return "r.ReadDouble()";
                case "bool": return "r.ReadBoolean()";
                case "long": return "r.ReadInt64()";
                case "byte": return "r.ReadByte()";
                case "sbyte": return "r.ReadSByte()";
                case "char": return "(char)r.ReadUInt16()";
                case "short": return "r.ReadInt16()";
                case "ushort": return "r.ReadUInt16()";
                case "uint": return "r.ReadUInt32()";
                case "ulong": return "r.ReadUInt64()";
                case "string":
                    return "((Func<string?>)(() => { int slen = r.ReadInt32(); if (slen < 0) return null; if (slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(slen)); }))()";
                case "Vector2": return "new Vector2(r.ReadSingle(), r.ReadSingle())";
                case "Vector3": return "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Vector4": return "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Quaternion": return "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Matrix4x4":
                    return "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color": return "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color32": return "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())";
                case "Rect": return "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "RangeInt": return "new RangeInt(r.ReadInt32(), r.ReadInt32())";
                case "enum": return GetEnumReadExpression(f);
                case "assetRef":
                    return $"((Func<{f.TypeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {f.TypeName}.Empty; return {f.TypeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()";
                default: return "default";
            }
        }

        private static string GetEnumReadExpression(SerializableFieldInfo f)
        {
            string readCall;
            switch (f.EnumUnderlyingType)
            {
                case "System.Byte": readCall = "r.ReadByte()"; break;
                case "System.SByte": readCall = "r.ReadSByte()"; break;
                case "System.Int16": readCall = "r.ReadInt16()"; break;
                case "System.UInt16": readCall = "r.ReadUInt16()"; break;
                case "System.Int32": readCall = "r.ReadInt32()"; break;
                case "System.UInt32": readCall = "r.ReadUInt32()"; break;
                case "System.Int64": readCall = "r.ReadInt64()"; break;
                case "System.UInt64": readCall = "r.ReadUInt64()"; break;
                default: readCall = "r.ReadInt32()"; break;
            }
            return $"({f.TypeName}){readCall}";
        }

        /// <summary>
        /// Returns the write expression for a single element value given its category and a variable expression.
        /// The expression writes the raw value to "tw" (no field name or length prefix).
        /// </summary>
        private static string GetElementWriteExpression(string varExpr, string? category, string? typeName, string? enumUnderlyingType)
        {
            switch (category)
            {
                case "int":
                case "float":
                case "double":
                case "bool":
                case "long":
                case "byte":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "sbyte":
                    return $"tw.Write({varExpr})";
                case "char":
                    return $"tw.Write((ushort){varExpr})";
                case "string":
                    return $"{{ var __s = {varExpr}; if (__s == null) {{ tw.Write(-1); }} else {{ var __sb = Encoding.UTF8.GetBytes(__s); tw.Write(__sb.Length); tw.Write(__sb); }} }}";
                case "Vector2":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); }}";
                case "Vector3":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); }}";
                case "Vector4":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}.W); }}";
                case "Quaternion":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}.W); }}";
                case "Matrix4x4":
                    return $"{{ var __m = {varExpr}; tw.Write(__m.M11); tw.Write(__m.M12); tw.Write(__m.M13); tw.Write(__m.M14); tw.Write(__m.M21); tw.Write(__m.M22); tw.Write(__m.M23); tw.Write(__m.M24); tw.Write(__m.M31); tw.Write(__m.M32); tw.Write(__m.M33); tw.Write(__m.M34); tw.Write(__m.M41); tw.Write(__m.M42); tw.Write(__m.M43); tw.Write(__m.M44); }}";
                case "Color":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}.A); }}";
                case "Color32":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}.A); }}";
                case "Rect":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Width); tw.Write({varExpr}.Height); }}";
                case "RangeInt":
                    return $"{{ tw.Write({varExpr}.Start); tw.Write({varExpr}.Length); }}";
                case "enum":
                    return GetEnumElementWriteExpression(varExpr, typeName, enumUnderlyingType);
                case "data":
                    return $"{{ var __ed = {varExpr} as Acacia.Engine.AcaciaData; var __eid = __ed?.Id.ToString() ?? \"\"; var __eb = Encoding.UTF8.GetBytes(__eid); tw.Write(__eb.Length); tw.Write(__eb); }}";
                case "assetRef":
                    return $"{{ var __assetId = {varExpr}.Id.ToString(); var __bytes = Encoding.UTF8.GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}";
                case "serializable":
                    return $"WriteSerializable_{SanitizeTypeName(typeName ?? "")}(tw, {varExpr})";
                default:
                    return "{ }";
            }
        }

        private static string GetEnumElementWriteExpression(string varExpr, string? typeName, string? enumUnderlyingType)
        {
            switch (enumUnderlyingType)
            {
                case "System.Byte": return $"tw.Write((byte){varExpr})";
                case "System.SByte": return $"tw.Write((sbyte){varExpr})";
                case "System.Int16": return $"tw.Write((short){varExpr})";
                case "System.UInt16": return $"tw.Write((ushort){varExpr})";
                case "System.Int32": return $"tw.Write((int){varExpr})";
                case "System.UInt32": return $"tw.Write((uint){varExpr})";
                case "System.Int64": return $"tw.Write((long){varExpr})";
                case "System.UInt64": return $"tw.Write((ulong){varExpr})";
                default: return $"tw.Write((int){varExpr})";
            }
        }

        /// <summary>
        /// Returns the read expression for a single element given its category.
        /// Reads from "r" (BinaryReader). For enum elements, typeName is needed for cast.
        /// </summary>
        private static string GetElementReadExpression(string? category, string? typeName, string? enumUnderlyingType)
        {
            switch (category)
            {
                case "int": return "r.ReadInt32()";
                case "float": return "r.ReadSingle()";
                case "double": return "r.ReadDouble()";
                case "bool": return "r.ReadBoolean()";
                case "long": return "r.ReadInt64()";
                case "byte": return "r.ReadByte()";
                case "sbyte": return "r.ReadSByte()";
                case "char": return "(char)r.ReadUInt16()";
                case "short": return "r.ReadInt16()";
                case "ushort": return "r.ReadUInt16()";
                case "uint": return "r.ReadUInt32()";
                case "ulong": return "r.ReadUInt64()";
                case "string":
                    return "((Func<string?>)(() => { int __slen = r.ReadInt32(); if (__slen < 0) return null; if (__slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(__slen)); }))()";
                case "Vector2": return "new Vector2(r.ReadSingle(), r.ReadSingle())";
                case "Vector3": return "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Vector4": return "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Quaternion": return "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Matrix4x4":
                    return "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color": return "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color32": return "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())";
                case "Rect": return "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "RangeInt": return "new RangeInt(r.ReadInt32(), r.ReadInt32())";
                case "enum":
                    return GetEnumElementReadExpression(typeName, enumUnderlyingType);
                case "data":
                    return "((Func<Acacia.Engine.AcaciaData?>)(() => { int __blen = r.ReadInt32(); if (__blen <= 0) return null; string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen)); var __assetRef = Acacia.Engine.AssetRef<Acacia.Engine.AcaciaData>.From(Acacia.Engine.AssetId.Parse(__aid)); return Acacia.Engine.Assets.TryGetLoaded(__assetRef, out Acacia.Engine.AcaciaData? __asset) ? __asset : null; }))()";
                case "assetRef":
                    return $"((Func<{typeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {typeName}.Empty; return {typeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()";
                case "serializable":
                    return $"ReadSerializable_{SanitizeTypeName(typeName ?? "")}(r)";
                default: return "default";
            }
        }

        private static string GetEnumElementReadExpression(string? typeName, string? enumUnderlyingType)
        {
            string readCall;
            switch (enumUnderlyingType)
            {
                case "System.Byte": readCall = "r.ReadByte()"; break;
                case "System.SByte": readCall = "r.ReadSByte()"; break;
                case "System.Int16": readCall = "r.ReadInt16()"; break;
                case "System.UInt16": readCall = "r.ReadUInt16()"; break;
                case "System.Int32": readCall = "r.ReadInt32()"; break;
                case "System.UInt32": readCall = "r.ReadUInt32()"; break;
                case "System.Int64": readCall = "r.ReadInt64()"; break;
                case "System.UInt64": readCall = "r.ReadUInt64()"; break;
                default: readCall = "r.ReadInt32()"; break;
            }
            return $"({typeName}){readCall}";
        }

        private static void EmitComplexWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                    EmitArrayWriteCode(sb, indent, varName, f);
                    break;
                case "list":
                    EmitListWriteCode(sb, indent, varName, f);
                    break;
                case "dictionary":
                    EmitDictionaryWriteCode(sb, indent, varName, f);
                    break;
                case "data":
                    EmitDataWriteCode(sb, indent, varName, f);
                    break;
                case "serializable":
                    EmitSerializableFieldWriteCode(sb, indent, varName, f);
                    break;
                case "assetRefBare":
                    EmitAssetRefBareWriteCode(sb, indent, varName, f);
                    break;
                case "nodeRef":
                    EmitNodeRefWriteCode(sb, indent, varName, f);
                    break;
                case "componentRef":
                    EmitComponentRefWriteCode(sb, indent, varName, f);
                    break;
            }
        }

        private static void EmitArrayWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string elemWrite = GetElementWriteExpression($"__arr[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __arr = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__arr == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__arr.Length);");
            sb.AppendLine($"{indent}        for (int __i = 0; __i < __arr.Length; __i++)");
            sb.AppendLine($"{indent}            {elemWrite};");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitListWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string elemWrite = GetElementWriteExpression($"__lst[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __lst = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__lst == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__lst.Count);");
            sb.AppendLine($"{indent}        for (int __i = 0; __i < __lst.Count; __i++)");
            sb.AppendLine($"{indent}            {elemWrite};");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitDictionaryWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string keyWrite = GetElementWriteExpression("__kv.Key", f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
            string valWrite = GetElementWriteExpression("__kv.Value", f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __d = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__d == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__d.Count);");
            sb.AppendLine($"{indent}        foreach (var __kv in __d) {{");
            sb.AppendLine($"{indent}            {keyWrite};");
            sb.AppendLine($"{indent}            {valWrite};");
            sb.AppendLine($"{indent}        }}");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitSerializableFieldWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string safeName = SanitizeTypeName(f.TypeName);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => WriteSerializable_{safeName}(tw, {GetFieldValueExpression(varName, f)}));");
        }

        private static void EmitDataWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __d = {GetFieldValueExpression(varName, f)} as Acacia.Engine.AcaciaData;");
            sb.AppendLine($"{indent}    var __id = __d?.Id.ToString() ?? \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitComplexReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                    EmitArrayReadCode(sb, indent, f);
                    break;
                case "list":
                    EmitListReadCode(sb, indent, f);
                    break;
                case "dictionary":
                    EmitDictionaryReadCode(sb, indent, f);
                    break;
                case "data":
                    EmitDataReadCode(sb, indent, f);
                    break;
                case "serializable":
                    EmitSerializableFieldReadCode(sb, indent, f);
                    break;
                case "assetRefBare":
                    EmitAssetRefBareReadCode(sb, indent, f);
                    break;
                case "nodeRef":
                    EmitNodeRefReadCode(sb, indent, f);
                    break;
                case "componentRef":
                    EmitComponentRefReadCode(sb, indent, f);
                    break;
            }
        }

        private static void EmitArrayReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new {f.ElementTypeName}[__c];");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
            sb.AppendLine($"{indent}        __value[__i] = {elemRead};");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitListReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.List<{f.ElementTypeName}>(__c);");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
            sb.AppendLine($"{indent}        __value.Add({elemRead});");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitDictionaryReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string keyRead = GetElementReadExpression(f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
            string valRead = GetElementReadExpression(f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.Dictionary<{f.KeyTypeName}, {f.ValueTypeName}>(__c);");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++) {{");
            sb.AppendLine($"{indent}        var __k = {keyRead};");
            sb.AppendLine($"{indent}        var __v = {valRead};");
            sb.AppendLine($"{indent}        __value[__k] = __v;");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitSerializableFieldReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string safeName = SanitizeTypeName(f.TypeName);
            sb.AppendLine(GetSetFieldStatement(indent, "obj", f, $"ReadSerializable_{safeName}(r)"));
        }

        private static void EmitDataReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    var __assetRef = Acacia.Engine.AssetRef<{f.TypeName}>.From(Acacia.Engine.AssetId.Parse(__aid));");
            sb.AppendLine($"{indent}    Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__asset"));
            sb.AppendLine($"{indent}}}");
        }

        // ---- Reference field emitters (opaque Guid-as-string, eager-resolved on read) ----

        /// <summary>
        /// Library reference: a bare Asset subclass. Writes the AssetId Guid as a
        /// length-prefixed UTF8 string (empty when unassigned). Mirrors the AcaciaData
        /// "data" path but for any Asset subtype.
        /// </summary>
        private static void EmitAssetRefBareWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __a = {GetFieldValueExpression(varName, f)} as global::Acacia.Engine.Asset;");
            sb.AppendLine($"{indent}    var __id = __a?.Id.ToString() ?? \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitAssetRefBareReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    var __assetRef = global::Acacia.Engine.AssetRef<{f.TypeName}>.From(global::Acacia.Engine.AssetId.Parse(__aid));");
            sb.AppendLine($"{indent}    global::Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__asset"));
            sb.AppendLine($"{indent}}}");
        }

        /// <summary>
        /// World reference: a live Node. Writes the node's NodeId Guid as a length-prefixed
        /// UTF8 string (empty when null or not alive). On read, eager-resolves via
        /// World.TryGetNode (or default(Node) when missing/dangling).
        /// </summary>
        private static void EmitNodeRefWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __n = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    var __id = (__n != null && __n.IsAlive) ? __n.Id.Value.ToString() : \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitNodeRefReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "default"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __nid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    global::Acacia.Engine.Node? __node = null;");
            sb.AppendLine($"{indent}    if (System.Guid.TryParse(__nid, out var __g))");
            sb.AppendLine($"{indent}        global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out __node);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__node"));
            sb.AppendLine($"{indent}}}");
        }

        /// <summary>
        /// World reference: a component on a node. Writes the OWNING node's NodeId Guid as a
        /// length-prefixed UTF8 string (empty when null or not alive). On read, resolves the
        /// node via World.TryGetNode then node.TryGet&lt;T&gt; (or null when missing/dangling).
        /// </summary>
        private static void EmitComponentRefWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __c = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    var __id = (__c != null && __c.IsAlive) ? __c.Node.Id.Value.ToString() : \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitComponentRefReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __nid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    {f.TypeName}? __comp = null;");
            sb.AppendLine($"{indent}    if (System.Guid.TryParse(__nid, out var __g) &&");
            sb.AppendLine($"{indent}        global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out var __node) && __node != null)");
            sb.AppendLine($"{indent}        __node.TryGet<{f.TypeName}>(out __comp);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__comp"));
            sb.AppendLine($"{indent}}}");
        }
    }

    internal sealed class FixedNativeFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; }
        public IReadOnlyList<string> Aliases { get; private set; } = Array.Empty<string>();
        /// <summary>The blob struct field type name (e.g., "float", "int", "bool").</summary>
        public string TypeName { get; }
        /// <summary>
        /// For enum fields, the code-qualified enum type name used for casting
        /// (e.g., "global::MyGame.MyEnum"). Null for non-enum fields.
        /// </summary>
        public string? EnumTypeName { get; }
        public string? AssetRefTypeName { get; }
        /// <summary>
        /// For a <c>componentRef</c> fixed field, the code-qualified component type
        /// used in the <c>node.TryGet&lt;T&gt;</c> resolve on read. Null otherwise.
        /// </summary>
        public string? RefComponentTypeName { get; }
        /// <summary>Whether this field is an enum type.</summary>
        public bool IsEnum { get; }
        public bool UseAccessor { get; }
        public bool HasInitializer { get; }
        public string DefaultValueJson { get; }

        public FixedNativeFieldInfo(
            string name,
            string typeName,
            string? enumTypeName = null,
            string? assetRefTypeName = null,
            string? refComponentTypeName = null,
            bool isEnum = false,
            bool useAccessor = false,
            bool hasInitializer = false,
            string defaultValueJson = "null",
            IReadOnlyList<string>? memberPath = null)
        {
            Name = name;
            MemberPath = memberPath ?? new[] { name };
            TypeName = typeName;
            EnumTypeName = enumTypeName;
            AssetRefTypeName = assetRefTypeName;
            RefComponentTypeName = refComponentTypeName;
            IsEnum = isEnum;
            UseAccessor = useAccessor;
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
        }

        public void SetAliases(IReadOnlyList<string> aliases)
        {
            Aliases = aliases;
        }
    }

    internal sealed class SerializableFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; private set; }
        public IReadOnlyList<string> Aliases { get; private set; } = Array.Empty<string>();
        public IReadOnlyDictionary<string, IReadOnlyList<string>> ElementLayoutAliases { get; private set; } =
            new Dictionary<string, IReadOnlyList<string>>(StringComparer.Ordinal);
        public IReadOnlyDictionary<string, IReadOnlyList<string>> KeyLayoutAliases { get; private set; } =
            new Dictionary<string, IReadOnlyList<string>>(StringComparer.Ordinal);
        public IReadOnlyDictionary<string, IReadOnlyList<string>> ValueLayoutAliases { get; private set; } =
            new Dictionary<string, IReadOnlyList<string>>(StringComparer.Ordinal);
        public string TypeName { get; }
        public string Category { get; }
        public string? ElementTypeName { get; }
        public string? ElementCategory { get; }
        public string? KeyTypeName { get; }
        public string? KeyCategory { get; }
        public string? ValueTypeName { get; }
        public string? ValueCategory { get; }
        public string? EnumUnderlyingType { get; }
        /// <summary>For enum elements in arrays/lists/dicts, the underlying type of the enum.</summary>
        public string? ElementEnumUnderlyingType { get; }
        public string? KeyEnumUnderlyingType { get; }
        public string? ValueEnumUnderlyingType { get; }
        public IReadOnlyList<string> EnumVariants { get; }
        public IReadOnlyList<string> ElementEnumVariants { get; }
        public IReadOnlyList<string> KeyEnumVariants { get; }
        public IReadOnlyList<string> ValueEnumVariants { get; }
        /// <summary>
        /// For [Serializable] types, the recursively classified sub-fields.
        /// Null for non-serializable categories.
        /// </summary>
        public List<SerializableFieldInfo>? SubFields { get; }
        /// <summary>For collections with [Serializable] element types, the element's sub-fields.</summary>
        public List<SerializableFieldInfo>? ElementSubFields { get; }
        /// <summary>For dictionaries with [Serializable] key types, the key's sub-fields.</summary>
        public List<SerializableFieldInfo>? KeySubFields { get; }
        /// <summary>For dictionaries with [Serializable] value types, the value's sub-fields.</summary>
        public List<SerializableFieldInfo>? ValueSubFields { get; }
        /// <summary>Property attributes (Range, Tooltip, etc.) collected from the field declaration.</summary>
        public List<FieldAttributeData> Attributes { get; }
        public string? AssetTypeName { get; }
        public string? AssetTypeDisplayName { get; }
        public string? ComponentTypeDescriptorKey { get; }
        public string? ElementComponentTypeDescriptorKey { get; }
        public string? ValueComponentTypeDescriptorKey { get; }
        public bool UseAccessor { get; }
        public bool HasInitializer { get; private set; }
        public string? DefaultValueJson { get; private set; }
        public string? DescriptorDefaultValueJson { get; private set; }
        public bool IsNativeBacked { get; private set; }

        public SerializableFieldInfo(string name, string typeName, string category,
            string? elementTypeName = null, string? elementCategory = null,
            string? keyTypeName = null, string? keyCategory = null,
            string? valueTypeName = null, string? valueCategory = null,
            string? enumUnderlyingType = null,
            string? elementEnumUnderlyingType = null,
            string? keyEnumUnderlyingType = null,
            string? valueEnumUnderlyingType = null,
            List<string>? enumVariants = null,
            List<string>? elementEnumVariants = null,
            List<string>? keyEnumVariants = null,
            List<string>? valueEnumVariants = null,
            List<SerializableFieldInfo>? subFields = null,
            List<SerializableFieldInfo>? elementSubFields = null,
            List<SerializableFieldInfo>? keySubFields = null,
            List<SerializableFieldInfo>? valueSubFields = null,
            List<FieldAttributeData>? attributes = null,
            string? assetTypeName = null,
            string? assetTypeDisplayName = null,
            string? componentTypeDescriptorKey = null,
            string? elementComponentTypeDescriptorKey = null,
            string? valueComponentTypeDescriptorKey = null,
            bool useAccessor = false,
            IReadOnlyList<string>? memberPath = null)
        {
            Name = name;
            MemberPath = memberPath ?? new[] { name };
            TypeName = typeName;
            Category = category;
            ElementTypeName = elementTypeName;
            ElementCategory = elementCategory;
            KeyTypeName = keyTypeName;
            KeyCategory = keyCategory;
            ValueTypeName = valueTypeName;
            ValueCategory = valueCategory;
            EnumUnderlyingType = enumUnderlyingType;
            ElementEnumUnderlyingType = elementEnumUnderlyingType;
            KeyEnumUnderlyingType = keyEnumUnderlyingType;
            ValueEnumUnderlyingType = valueEnumUnderlyingType;
            EnumVariants = enumVariants ?? new List<string>();
            ElementEnumVariants = elementEnumVariants ?? new List<string>();
            KeyEnumVariants = keyEnumVariants ?? new List<string>();
            ValueEnumVariants = valueEnumVariants ?? new List<string>();
            SubFields = subFields;
            ElementSubFields = elementSubFields;
            KeySubFields = keySubFields;
            ValueSubFields = valueSubFields;
            Attributes = attributes ?? new List<FieldAttributeData>();
            AssetTypeName = assetTypeName;
            AssetTypeDisplayName = assetTypeDisplayName;
            ComponentTypeDescriptorKey = componentTypeDescriptorKey;
            ElementComponentTypeDescriptorKey = elementComponentTypeDescriptorKey;
            ValueComponentTypeDescriptorKey = valueComponentTypeDescriptorKey;
            UseAccessor = useAccessor;
        }

        public void SetDefaultValue(
            bool hasInitializer,
            string defaultValueJson,
            string? descriptorDefaultValueJson)
        {
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
            DescriptorDefaultValueJson = descriptorDefaultValueJson;
        }

        public void SetNativeBacked(bool isNativeBacked)
        {
            IsNativeBacked = isNativeBacked;
        }

        public void SetMemberPath(IReadOnlyList<string> memberPath)
        {
            MemberPath = memberPath;
        }

        public void SetAliases(IReadOnlyList<string> aliases)
        {
            Aliases = aliases;
        }

        public void SetLayoutAliases(
            IReadOnlyDictionary<string, IReadOnlyList<string>> element,
            IReadOnlyDictionary<string, IReadOnlyList<string>> key,
            IReadOnlyDictionary<string, IReadOnlyList<string>> value)
        {
            ElementLayoutAliases = element;
            KeyLayoutAliases = key;
            ValueLayoutAliases = value;
        }
    }

    internal sealed class AggregateFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; }
        public IReadOnlyList<string> Aliases { get; private set; } = Array.Empty<string>();
        public string TypeName { get; }
        public bool IsValueType { get; }

        public AggregateFieldInfo(
            string name,
            IReadOnlyList<string> memberPath,
            string typeName,
            bool isValueType)
        {
            Name = name;
            MemberPath = memberPath;
            TypeName = typeName;
            IsValueType = isValueType;
        }

        public void SetAliases(IReadOnlyList<string> aliases)
        {
            Aliases = aliases;
        }
    }

    internal sealed class BehaviourInfo
    {
        public string FullyQualifiedName { get; }
        public IReadOnlyList<string> TypeAliases { get; }
        public string CodeQualifiedName { get; }
        public string AccessibilityKeyword { get; }
        public ulong TypeId { get; }
        public byte CallbackMask { get; }
        public int ExecutionOrder { get; }
        public string Dimension { get; }
        public List<FixedNativeFieldInfo> FixedNativeFields { get; }
        public List<SerializableFieldInfo> DynamicFields { get; }
        public List<SerializableFieldInfo> SerializableFields { get; }
        public List<AggregateFieldInfo> AggregateFields { get; }
        public Location? Location { get; }
        public List<ulong> RequiredComponentTypeIds { get; }
        public List<string> RequiredComponentNames { get; }
        public bool DisallowMultiple { get; }
        public bool IsPartial { get; }
        public IReadOnlyList<RenamedFromViolation> RenamedFromViolations { get; }

        public BehaviourInfo(string fullyQualifiedName, string codeQualifiedName, string accessibilityKeyword, ulong typeId, byte callbackMask, int executionOrder, string dimension, List<FixedNativeFieldInfo> fixedNativeFields, List<SerializableFieldInfo> dynamicFields, List<SerializableFieldInfo> serializableFields, List<AggregateFieldInfo> aggregateFields, bool isPartial, Location? location = null, List<ulong>? requiredComponentTypeIds = null, List<string>? requiredComponentNames = null, bool disallowMultiple = false, IReadOnlyList<string>? typeAliases = null, IReadOnlyList<RenamedFromViolation>? renamedFromViolations = null)
        {
            FullyQualifiedName = fullyQualifiedName;
            TypeAliases = typeAliases ?? Array.Empty<string>();
            CodeQualifiedName = codeQualifiedName;
            AccessibilityKeyword = accessibilityKeyword;
            TypeId = typeId;
            CallbackMask = callbackMask;
            ExecutionOrder = executionOrder;
            Dimension = dimension;
            FixedNativeFields = fixedNativeFields;
            DynamicFields = dynamicFields;
            SerializableFields = serializableFields;
            AggregateFields = aggregateFields;
            Location = location;
            RequiredComponentTypeIds = requiredComponentTypeIds ?? new List<ulong>();
            RequiredComponentNames = requiredComponentNames ?? new List<string>();
            DisallowMultiple = disallowMultiple;
            IsPartial = isPartial;
            RenamedFromViolations = renamedFromViolations ?? Array.Empty<RenamedFromViolation>();
        }
    }

    internal sealed class RenamedFromViolation
    {
        public string Owner { get; }
        public string Message { get; }
        public Location Location { get; }

        public RenamedFromViolation(string owner, string message, Location location)
        {
            Owner = owner;
            Message = message;
            Location = location;
        }
    }

    internal sealed class InterfaceViolation : IEquatable<InterfaceViolation>
    {
        public string ClassName { get; }
        public List<InterfaceViolationEntry> Violations { get; }
        public Location Location { get; }

        public InterfaceViolation(string className, List<InterfaceViolationEntry> violations, Location location)
        {
            ClassName = className;
            Violations = violations;
            Location = location;
        }

        public bool Equals(InterfaceViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (Violations.Count != other.Violations.Count) return false;
            for (int i = 0; i < Violations.Count; i++)
            {
                if (!Violations[i].Equals(other.Violations[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var v in Violations)
            {
                hash = hash * 31 + v.GetHashCode();
            }
            return hash;
        }
    }

    internal sealed class InterfaceViolationEntry : IEquatable<InterfaceViolationEntry>
    {
        public string InterfaceName { get; }
        public string RequiredBase { get; }

        public InterfaceViolationEntry(string interfaceName, string requiredBase)
        {
            InterfaceName = interfaceName;
            RequiredBase = requiredBase;
        }

        public bool Equals(InterfaceViolationEntry? other)
        {
            if (other is null) return false;
            return InterfaceName == other.InterfaceName && RequiredBase == other.RequiredBase;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolationEntry);

        public override int GetHashCode() => InterfaceName.GetHashCode() ^ RequiredBase.GetHashCode();
    }

    internal sealed class NativeFieldViolation : IEquatable<NativeFieldViolation>
    {
        public string ClassName { get; }
        public List<NativeFieldViolationEntry> Fields { get; }
        public Location Location { get; }

        public NativeFieldViolation(string className, List<NativeFieldViolationEntry> fields, Location location)
        {
            ClassName = className;
            Fields = fields;
            Location = location;
        }

        public bool Equals(NativeFieldViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (Fields.Count != other.Fields.Count) return false;
            for (int i = 0; i < Fields.Count; i++)
            {
                if (!Fields[i].Equals(other.Fields[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var f in Fields)
            {
                hash = hash * 31 + f.GetHashCode();
            }
            return hash;
        }
    }

    internal sealed class NativeFieldViolationEntry : IEquatable<NativeFieldViolationEntry>
    {
        public string FieldName { get; }
        public string TypeName { get; }

        public NativeFieldViolationEntry(string fieldName, string typeName)
        {
            FieldName = fieldName;
            TypeName = typeName;
        }

        public bool Equals(NativeFieldViolationEntry? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName && TypeName == other.TypeName;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolationEntry);

        public override int GetHashCode() => FieldName.GetHashCode() ^ TypeName.GetHashCode();
    }

    internal sealed class PartialRequirementViolation : IEquatable<PartialRequirementViolation>
    {
        public string ClassName { get; }
        public List<string> FieldNames { get; }
        public Location Location { get; }

        public PartialRequirementViolation(string className, List<string> fieldNames, Location location)
        {
            ClassName = className;
            FieldNames = fieldNames;
            Location = location;
        }

        public bool Equals(PartialRequirementViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (FieldNames.Count != other.FieldNames.Count) return false;
            for (int i = 0; i < FieldNames.Count; i++)
            {
                if (FieldNames[i] != other.FieldNames[i]) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as PartialRequirementViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (string fieldName in FieldNames)
            {
                hash = hash * 31 + fieldName.GetHashCode();
            }
            return hash;
        }
    }

    internal sealed class UnsupportedScriptShapeViolation : IEquatable<UnsupportedScriptShapeViolation>
    {
        public string ClassName { get; }
        public Location Location { get; }

        public UnsupportedScriptShapeViolation(string className, Location location)
        {
            ClassName = className;
            Location = location;
        }

        public bool Equals(UnsupportedScriptShapeViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            return ClassName == other.ClassName;
        }

        public override bool Equals(object? obj) => Equals(obj as UnsupportedScriptShapeViolation);

        public override int GetHashCode() => ClassName.GetHashCode();
    }

    internal readonly struct FieldDefaultInfo
    {
        public bool HasInitializer { get; }
        public string DefaultValueJson { get; }
        public string? DescriptorDefaultValueJson { get; }

        public FieldDefaultInfo(
            bool hasInitializer,
            string defaultValueJson,
            string? descriptorDefaultValueJson)
        {
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
            DescriptorDefaultValueJson = descriptorDefaultValueJson;
        }
    }

    internal sealed class AggregateLeafInfo
    {
        public IReadOnlyList<string> RelativePath { get; }
        public IFieldSymbol Field { get; }
        public SerializableFieldInfo FieldInfo { get; }

        public AggregateLeafInfo(
            IReadOnlyList<string> relativePath,
            IFieldSymbol field,
            SerializableFieldInfo fieldInfo)
        {
            RelativePath = relativePath;
            Field = field;
            FieldInfo = fieldInfo;
        }
    }

    internal sealed class ConstructorFieldWriteViolation : IEquatable<ConstructorFieldWriteViolation>
    {
        public string ClassName { get; }
        public List<ConstructorFieldWriteSite> Sites { get; }

        public ConstructorFieldWriteViolation(
            string className,
            List<ConstructorFieldWriteSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(ConstructorFieldWriteViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as ConstructorFieldWriteViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (ConstructorFieldWriteSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }

    internal sealed class ConstructorFieldWriteSite : IEquatable<ConstructorFieldWriteSite>
    {
        public string FieldName { get; }
        public Location Location { get; }

        public ConstructorFieldWriteSite(string fieldName, Location location)
        {
            FieldName = fieldName;
            Location = location;
        }

        public bool Equals(ConstructorFieldWriteSite? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
        }

        public override bool Equals(object? obj) => Equals(obj as ConstructorFieldWriteSite);

        public override int GetHashCode()
        {
            int hash = FieldName.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            hash = hash * 31 + (Location.SourceTree?.FilePath.GetHashCode() ?? 0);
            return hash;
        }
    }

    internal sealed class NativeCollectionInitializerViolation : IEquatable<NativeCollectionInitializerViolation>
    {
        public string ClassName { get; }
        public List<NativeCollectionInitializerSite> Sites { get; }

        public NativeCollectionInitializerViolation(
            string className,
            List<NativeCollectionInitializerSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(NativeCollectionInitializerViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeCollectionInitializerViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (NativeCollectionInitializerSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }

    internal sealed class NativeCollectionInitializerSite : IEquatable<NativeCollectionInitializerSite>
    {
        public string FieldName { get; }
        public Location Location { get; }

        public NativeCollectionInitializerSite(string fieldName, Location location)
        {
            FieldName = fieldName;
            Location = location;
        }

        public bool Equals(NativeCollectionInitializerSite? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
        }

        public override bool Equals(object? obj) => Equals(obj as NativeCollectionInitializerSite);

        public override int GetHashCode()
        {
            int hash = FieldName.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            hash = hash * 31 + (Location.SourceTree?.FilePath.GetHashCode() ?? 0);
            return hash;
        }
    }

    internal sealed class AggregateRoleInfo
    {
        public string Name { get; }
        public INamedTypeSymbol Type { get; }

        public AggregateRoleInfo(string name, INamedTypeSymbol type)
        {
            Name = name;
            Type = type;
        }
    }

    internal sealed class NativeAggregateViolation : IEquatable<NativeAggregateViolation>
    {
        public string ClassName { get; }
        public List<NativeAggregateViolationSite> Sites { get; }

        public NativeAggregateViolation(string className, List<NativeAggregateViolationSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(NativeAggregateViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeAggregateViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (NativeAggregateViolationSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }

    internal sealed class NativeAggregateViolationSite : IEquatable<NativeAggregateViolationSite>
    {
        public string AggregatePath { get; }
        public string Message { get; }
        public bool IsInitializer { get; }
        public Location Location { get; }

        public NativeAggregateViolationSite(
            string aggregatePath,
            string message,
            bool isInitializer,
            Location location)
        {
            AggregatePath = aggregatePath;
            Message = message;
            IsInitializer = isInitializer;
            Location = location;
        }

        public bool Equals(NativeAggregateViolationSite? other)
        {
            if (other is null) return false;
            return AggregatePath == other.AggregatePath &&
                Message == other.Message &&
                IsInitializer == other.IsInitializer &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
        }

        public override bool Equals(object? obj) => Equals(obj as NativeAggregateViolationSite);

        public override int GetHashCode()
        {
            int hash = AggregatePath.GetHashCode();
            hash = hash * 31 + Message.GetHashCode();
            hash = hash * 31 + IsInitializer.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            return hash;
        }
    }

    internal sealed class SerializableTypeInfo
    {
        public string CodeTypeName { get; }
        public List<SerializableFieldInfo> SubFields { get; }

        public SerializableTypeInfo(string codeTypeName, List<SerializableFieldInfo> subFields)
        {
            CodeTypeName = codeTypeName;
            SubFields = subFields;
        }
    }

    internal sealed class FieldAttributeData
    {
        public string Kind { get; }
        public Dictionary<string, string> Params { get; }

        public FieldAttributeData(string kind, Dictionary<string, string> parameters)
        {
            Kind = kind;
            Params = parameters;
        }
    }
}
