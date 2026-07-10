// Roslyn incremental source generator that discovers concrete AcaciaScript
// subclasses and emits ScriptRegistration.g.cs + ScriptFactory.g.cs + ScriptSync.g.cs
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

        private static readonly DiagnosticDescriptor UnsupportedSyncFieldRule = new DiagnosticDescriptor(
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

        // FullyQualifiedFormat includes UseSpecialTypes, which returns "float"
        // instead of "global::System.Single". We need the CLR name for lookup.
        private static readonly SymbolDisplayFormat ClrTypeFormat = new SymbolDisplayFormat(
            globalNamespaceStyle: SymbolDisplayGlobalNamespaceStyle.Included,
            typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces,
            genericsOptions: SymbolDisplayGenericsOptions.IncludeTypeParameters,
            miscellaneousOptions: SymbolDisplayMiscellaneousOptions.EscapeKeywordIdentifiers);

        private static readonly Dictionary<string, string> SupportedSyncTypes = new Dictionary<string, string>
        {
            { "System.Single", "float" },
            { "System.Int32", "int" },
            { "System.Boolean", "bool" },
            { "System.Byte", "byte" },
            { "System.Double", "double" },
            { "System.Int64", "long" },
            { "System.Int16", "short" },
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

                spc.AddSource("ScriptRegistration.g.cs", SourceText.From(BuildRegistration(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptFactory.g.cs", SourceText.From(BuildFactory(behaviours), Encoding.UTF8));
                spc.AddSource("ScriptSync.g.cs", SourceText.From(BuildSync(behaviours), Encoding.UTF8));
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

            IncrementalValuesProvider<SyncFieldViolation?> syncViolationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetSyncFieldViolation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(syncViolationProvider, static (spc, violation) =>
            {
                foreach (var entry in violation!.Fields)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        UnsupportedSyncFieldRule, violation.Location,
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

            List<SyncFieldInfo> syncFields = CollectSyncFields(symbol);
            List<SerializableFieldInfo> dynamicFields = CollectDynamicFields(symbol);
            List<SerializableFieldInfo> serializableFields = CollectSerializableFields(symbol);

            bool isPartial = classDecl.Modifiers.Any(SyntaxKind.PartialKeyword);
            return new BehaviourInfo(fullyQualifiedName, codeQualifiedName, AccessibilityKeyword(symbol.DeclaredAccessibility), typeId, callbackMask, executionOrder, dimension, syncFields, dynamicFields, serializableFields, isPartial, classDecl.Identifier.GetLocation(), requiredComponentTypeIds, requiredComponentNames, disallowMultiple);
        }

        /// <summary>
        /// Unified field discovery. Collects fields that should be ECS-synced:
        /// - Public instance fields (not static, not const) -> ECS-backed unless [NonSerialized]
        /// - [SerializeField] private/internal fields -> ECS-backed unless [NonSerialized]
        /// - [NonSerialized] fields -> excluded from everything
        /// - Fixed-size unmanaged types are stored in the script field blob.
        /// - Dynamic types are collected separately for DynamicScriptFields.
        /// </summary>
        private static List<SyncFieldInfo> CollectSyncFields(INamedTypeSymbol symbol)
        {
            List<SyncFieldInfo> syncFields = new List<SyncFieldInfo>();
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

                    // This field should be synced. Resolve its type.
                    string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                        .Replace("global::", string.Empty);

                    if (TryGetAssetRefType(field.Type, out _, out _))
                    {
                        syncFields.Add(new SyncFieldInfo(
                            field.Name,
                            "assetRef",
                            assetRefTypeName: codeTypeName,
                            useAccessor: useAccessor));
                        continue;
                    }

                    // World reference: a live Node. Stored as the target node's
                    // NodeId Guid in a 16-byte fixed slot (tag 18), so the native
                    // side can remap it when a node asset is instantiated.
                    if (IsNodeType(field.Type))
                    {
                        syncFields.Add(new SyncFieldInfo(
                            field.Name,
                            "nodeRef",
                            useAccessor: useAccessor));
                        continue;
                    }

                    // World reference: a component on a node. Stored as the OWNING
                    // node's NodeId Guid (same 16-byte tag-18 slot); resolved via
                    // World.TryGetNode + node.TryGet<T> on read.
                    if (field.Type is INamedTypeSymbol componentType &&
                        InheritsFrom(componentType, "Component"))
                    {
                        syncFields.Add(new SyncFieldInfo(
                            field.Name,
                            "componentRef",
                            refComponentTypeName: codeTypeName,
                            useAccessor: useAccessor));
                        continue;
                    }

                    // Enum: resolve underlying type
                    if (field.Type.TypeKind == TypeKind.Enum)
                    {
                        var namedType = (INamedTypeSymbol)field.Type;
                        var underlyingType = namedType.EnumUnderlyingType;
                        if (underlyingType != null)
                        {
                            string underlyingName = underlyingType.ToDisplayString(ClrTypeFormat)
                                .Replace("global::", string.Empty);
                            if (SupportedSyncTypes.TryGetValue(underlyingName, out string? mappedName))
                            {
                                string enumCodeName = field.Type.ToDisplayString(
                                    SymbolDisplayFormat.FullyQualifiedFormat);
                                syncFields.Add(new SyncFieldInfo(
                                    field.Name, mappedName, enumCodeName, isEnum: true, useAccessor: useAccessor));
                                continue;
                            }
                        }
                    }

                    // Known fixed-size unmanaged types
                    if (SupportedSyncTypes.TryGetValue(fullTypeName, out string? mapped))
                    {
                        syncFields.Add(new SyncFieldInfo(field.Name, mapped, useAccessor: useAccessor));
                        continue;
                    }

                    // Variable-size fields are handled by CollectDynamicFields; unsupported
                    // fields are caught by the violation checker.
                }
                current = current.BaseType;
            }
            return syncFields;
        }

        private static List<SerializableFieldInfo> CollectDynamicFields(INamedTypeSymbol symbol)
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

                    if (IsFixedSyncField(field))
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
                    if (info != null && IsSupportedDynamicField(info))
                    {
                        dynamicFields.Add(info);
                    }
                }
                current = current.BaseType;
            }
            return dynamicFields;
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
        private static List<SerializableFieldInfo> CollectSerializableFields(INamedTypeSymbol symbol)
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
                List<string> enumVariants = enumType
                    .GetMembers()
                    .OfType<IFieldSymbol>()
                    .Where(member => member.HasConstantValue)
                    .Select(member => member.Name)
                    .ToList();
                return new SerializableFieldInfo(fieldName, codeTypeName, "enum",
                    enumUnderlyingType: underlyingName,
                    enumVariants: enumVariants,
                    useAccessor: useAccessor);
            }

            // Array (1D only)
            if (typeSymbol is IArrayTypeSymbol arrayType && arrayType.Rank == 1)
            {
                string elemCode = arrayType.ElementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = arrayType.ElementType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                if (IsSerializableElementType(elemFull, arrayType.ElementType))
                {
                    string? elemCat = ClassifyElementType(elemFull, arrayType.ElementType);
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(arrayType.ElementType);
                    List<SerializableFieldInfo>? elemSub = DiscoverElementSubFieldsIfSerializable(arrayType.ElementType, depth);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "array",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementEnumUnderlyingType: elemEnumUnderlying,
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
                if (IsSerializableElementType(elemFull, elemType))
                {
                    string? elemCat = ClassifyElementType(elemFull, elemType);
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(elemType);
                    List<SerializableFieldInfo>? elemSub = DiscoverElementSubFieldsIfSerializable(elemType, depth);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "list",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementSubFields: elemSub,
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
                if (IsSerializableElementType(keyFull, keyType) && IsSerializableElementType(valFull, valType))
                {
                    string? keyCat = ClassifyElementType(keyFull, keyType);
                    string? valCat = ClassifyElementType(valFull, valType);
                    string? keyEnumUnderlying = GetEnumUnderlyingTypeForSymbol(keyType);
                    string? valEnumUnderlying = GetEnumUnderlyingTypeForSymbol(valType);
                    List<SerializableFieldInfo>? keySub = DiscoverElementSubFieldsIfSerializable(keyType, depth);
                    List<SerializableFieldInfo>? valSub = DiscoverElementSubFieldsIfSerializable(valType, depth);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "dictionary",
                        keyTypeName: keyCode, keyCategory: keyCat,
                        valueTypeName: valCode, valueCategory: valCat,
                        keyEnumUnderlyingType: keyEnumUnderlying,
                        valueEnumUnderlyingType: valEnumUnderlying,
                        keySubFields: keySub,
                        valueSubFields: valSub,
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
                return new SerializableFieldInfo(fieldName, codeTypeName, "componentRef", useAccessor: useAccessor);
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
            string? cat = ClassifyElementType(
                typeSymbol.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty),
                typeSymbol);
            if (cat != "serializable") return null;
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

        /// <summary>
        /// True when the type is the engine's <c>Acacia.Engine.Node</c> world-reference type.
        /// </summary>
        private static bool IsNodeType(ITypeSymbol typeSymbol)
        {
            return typeSymbol is INamedTypeSymbol named &&
                named.Name == "Node" &&
                named.ContainingNamespace?.ToDisplayString() == "Acacia.Engine";
        }

        private static bool IsFixedSyncField(IFieldSymbol field)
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
            return SupportedSyncTypes.ContainsKey(fullTypeName);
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

        private static bool IsSupportedDynamicField(SerializableFieldInfo field)
        {
            if (field.Category == "string")
                return true;

            if ((field.Category == "array" || field.Category == "list") &&
                IsSupportedDynamicScalarCategory(field.ElementCategory))
                return true;

            if (field.Category == "dictionary" &&
                IsSupportedDynamicScalarCategory(field.KeyCategory) &&
                IsSupportedDynamicScalarCategory(field.ValueCategory))
                return true;

            return false;
        }

        /// <summary>
        /// True when a top-level script field type is representable by the generated
        /// opaque AOT serializer and therefore must NOT raise ACACIA002. This is broader
        /// than <see cref="IsSupportedDynamicField"/> (which gates the native ECS dynamic
        /// manifest): it also accepts the reference categories that serialize a Guid as an
        /// opaque UTF8 string and eager-resolve on read — Node/component world references
        /// and bare Asset library references — none of which emit a native field manifest.
        /// </summary>
        private static bool IsSerializerSupportedField(SerializableFieldInfo field)
        {
            if (IsReferenceCategory(field.Category))
                return true;

            return IsSupportedDynamicField(field);
        }

        /// <summary>
        /// The opaque reference categories: a Guid serialized as a UTF8 string that is
        /// eager-resolved to a live object on read. These persist via the saved-node TOML
        /// and survive hot-reload without any native type tag.
        /// </summary>
        private static bool IsReferenceCategory(string? category)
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
                    return new EcsDynamicFieldManifest(1, DynamicTagForCategory(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "list":
                    return new EcsDynamicFieldManifest(2, DynamicTagForCategory(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "dictionary":
                    return new EcsDynamicFieldManifest(
                        3,
                        0,
                        DynamicTagForCategory(field.KeyCategory, field.KeyEnumUnderlyingType),
                        DynamicTagForCategory(field.ValueCategory, field.ValueEnumUnderlyingType));
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic field category: " + field.Category);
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
                case "byte": return 12;
                case "string": return 13;
                case "sbyte": return 14;
                case "ushort": return 15;
                case "char": return 16;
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
        private static SyncFieldViolation? GetSyncFieldViolation(GeneratorSyntaxContext ctx)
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

            var violations = new List<SyncFieldViolationEntry>();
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

                if (IsFixedSyncField(field))
                    continue;

                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                SerializableFieldInfo? info = ClassifySerializableField(field.Name, codeTypeName, fullTypeName, field.Type);

                if (info == null || !IsSerializerSupportedField(info))
                {
                    violations.Add(new SyncFieldViolationEntry(field.Name, fullTypeName));
                }
            }

            if (violations.Count == 0)
            {
                return null;
            }

            return new SyncFieldViolation(
                symbol.Name,
                violations,
                classDecl.Identifier.GetLocation());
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
        // Deserialize/Sync/Factory members.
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
            sb.AppendLine("        public static void RegisterSyncAndSerializers()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.ScriptSync.RegisterAll();");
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
            sb.AppendLine("            return 1;");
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
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_start\")]");
            sb.AppendLine("        public static void NativeOnStart(ulong gcHandle, ulong entityBits) => ScriptBridge.Guard(\"OnStart\", gcHandle, () => ScriptBridge.InvokeStart(gcHandle, entityBits));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_update\")]");
            sb.AppendLine("        public static void NativeOnUpdate(ulong gcHandle, ulong entityBits, float deltaTime) => ScriptBridge.Guard(\"OnUpdate\", gcHandle, () => ScriptBridge.InvokeUpdate(gcHandle, entityBits, deltaTime));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_fixed_update\")]");
            sb.AppendLine("        public static void NativeOnFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime) => ScriptBridge.Guard(\"OnFixedUpdate\", gcHandle, () => ScriptBridge.InvokeFixedUpdate(gcHandle, entityBits, fixedDeltaTime));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_on_late_update\")]");
            sb.AppendLine("        public static void NativeOnLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime) => ScriptBridge.Guard(\"OnLateUpdate\", gcHandle, () => ScriptBridge.InvokeLateUpdate(gcHandle, entityBits, deltaTime));");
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
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_sync_to_ecs\")]");
            sb.AppendLine("        public static void NativeSyncToEcs(ulong gcHandle, nint blobPtr, uint blobSize) => ScriptBridge.Guard(\"SyncToEcs\", gcHandle, () => ScriptBridge.InvokeSyncToEcs(gcHandle, blobPtr, blobSize));");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_sync_from_ecs\")]");
            sb.AppendLine("        public static void NativeSyncFromEcs(ulong gcHandle, nint blobPtr, uint blobSize) => ScriptBridge.Guard(\"SyncFromEcs\", gcHandle, () => ScriptBridge.InvokeSyncFromEcs(gcHandle, blobPtr, blobSize));");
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
            sb.AppendLine("                ScriptSync.RegisterAll();");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSyncAndSerializers");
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
            sb.AppendLine("                ScriptSync.RegisterAll();");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSyncAndSerializers");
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
            sb.AppendLine("            ScriptSync.RegisterAll();");
            sb.AppendLine("            GeneratedScriptSerializer.Register();");
            AppendModuleCalls("            ", "RegisterSyncAndSerializers");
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

        private static string GetStructFieldType(string typeName)
        {
            if (typeName == "bool")
            {
                return "byte";
            }
            if (typeName == "assetRef" || typeName == "nodeRef" || typeName == "componentRef")
            {
                // All three are a 16-byte Guid blob in the fixed field struct.
                return "ScriptAssetRefBlob";
            }
            return typeName;
        }

        private static string GetFieldAccessorSuffix(string fieldName)
            => SanitizeIdentifier(fieldName);

        private static string GetGetterName(string fieldName)
            => "__acacia_get_" + GetFieldAccessorSuffix(fieldName);

        private static string GetSetterName(string fieldName)
            => "__acacia_set_" + GetFieldAccessorSuffix(fieldName);

        private static string GetFieldValueExpression(string varName, SyncFieldInfo field)
        {
            return field.UseAccessor
                ? $"{varName}.{GetGetterName(field.Name)}()"
                : $"{varName}.{field.Name}";
        }

        private static string GetFieldValueExpression(string varName, SerializableFieldInfo field)
        {
            return field.UseAccessor
                ? $"{varName}.{GetGetterName(field.Name)}()"
                : $"{varName}.{field.Name}";
        }

        private static string GetSetFieldStatement(string indent, string varName, SyncFieldInfo field, string valueExpression)
        {
            if (field.UseAccessor)
                return $"{indent}{varName}.{GetSetterName(field.Name)}({valueExpression});";

            return $"{indent}{varName}.{field.Name} = {valueExpression};";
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
        /// True for a fixed sync field the IL weaver leaves managed: the asset,
        /// node, and component reference fields (ECS value tags 17/18). Every other
        /// fixed field is a Tier-1 value field the weaver rewrites into a
        /// blob-backed property, so its bytes are no longer copied by dispatch nor
        /// persisted by the managed serializer (the ECS blob is authoritative).
        /// </summary>
        private static bool IsReferenceSyncField(SyncFieldInfo field)
        {
            return field.TypeName == "assetRef"
                || field.TypeName == "nodeRef"
                || field.TypeName == "componentRef";
        }

        /// <summary>
        /// The inline serializable fields the managed serializer must still persist:
        /// everything except the Tier-1 value fields the weaver blob-backs. Those
        /// woven fields survive an ALC hot-reload in native ECS storage, so saving
        /// or restoring them through managed reflection would fight the blob.
        /// </summary>
        private static List<SerializableFieldInfo> GetPersistedInlineFields(BehaviourInfo b)
        {
            HashSet<string> wovenValueNames = new HashSet<string>();
            foreach (SyncFieldInfo field in b.SyncFields)
            {
                if (!IsReferenceSyncField(field))
                    wovenValueNames.Add(field.Name);
            }

            List<SerializableFieldInfo> persisted = new List<SerializableFieldInfo>();
            foreach (SerializableFieldInfo field in GetInlineSerializableFields(b.SerializableFields))
            {
                if (!wovenValueNames.Contains(field.Name))
                    persisted.Add(field);
            }

            return persisted;
        }

        private static string BuildSync(List<BehaviourInfo> behaviours)
        {
            List<BehaviourInfo> syncBehaviours = new List<BehaviourInfo>();
            foreach (BehaviourInfo b in behaviours)
            {
                if (b.SyncFields.Count > 0 || b.DynamicFields.Count > 0)
                {
                    syncBehaviours.Add(b);
                }
            }

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.IO;");
            sb.AppendLine("using System.Numerics;");
            sb.AppendLine("using System.Runtime.CompilerServices;");
            sb.AppendLine("using System.Runtime.InteropServices;");
            sb.AppendLine("using System.Text;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");

            // The 16-byte Guid blob backs asset refs (tag 17) AND node/component
            // world refs (tag 18), so emit it when any of those fixed fields exist.
            bool usesGuidBlob = syncBehaviours.Any(static b => b.SyncFields.Any(
                static f => f.TypeName == "assetRef" || f.TypeName == "nodeRef" || f.TypeName == "componentRef"));
            if (usesGuidBlob)
            {
                sb.AppendLine("    [StructLayout(LayoutKind.Sequential)]");
                sb.AppendLine("    internal unsafe struct ScriptAssetRefBlob");
                sb.AppendLine("    {");
                sb.AppendLine("        public fixed byte Bytes[16];");
                sb.AppendLine();
                sb.AppendLine("        public Guid ToGuid()");
                sb.AppendLine("        {");
                sb.AppendLine("            byte[] bytes = new byte[16];");
                sb.AppendLine("            fixed (byte* ptr = Bytes)");
                sb.AppendLine("            {");
                sb.AppendLine("                for (int i = 0; i < 16; i++) bytes[i] = ptr[i];");
                sb.AppendLine("            }");
                sb.AppendLine("            if (BitConverter.IsLittleEndian)");
                sb.AppendLine("            {");
                sb.AppendLine("                (bytes[0], bytes[3]) = (bytes[3], bytes[0]);");
                sb.AppendLine("                (bytes[1], bytes[2]) = (bytes[2], bytes[1]);");
                sb.AppendLine("                (bytes[4], bytes[5]) = (bytes[5], bytes[4]);");
                sb.AppendLine("                (bytes[6], bytes[7]) = (bytes[7], bytes[6]);");
                sb.AppendLine("            }");
                sb.AppendLine("            return new Guid(bytes);");
                sb.AppendLine("        }");
                sb.AppendLine();
                sb.AppendLine("        public static ScriptAssetRefBlob FromGuid(Guid guid)");
                sb.AppendLine("        {");
                sb.AppendLine("            var result = new ScriptAssetRefBlob();");
                sb.AppendLine("            byte[] bytes = guid.ToByteArray();");
                sb.AppendLine("            if (BitConverter.IsLittleEndian)");
                sb.AppendLine("            {");
                sb.AppendLine("                (bytes[0], bytes[3]) = (bytes[3], bytes[0]);");
                sb.AppendLine("                (bytes[1], bytes[2]) = (bytes[2], bytes[1]);");
                sb.AppendLine("                (bytes[4], bytes[5]) = (bytes[5], bytes[4]);");
                sb.AppendLine("                (bytes[6], bytes[7]) = (bytes[7], bytes[6]);");
                sb.AppendLine("            }");
                sb.AppendLine("            byte* ptr = result.Bytes;");
                sb.AppendLine("            for (int i = 0; i < 16; i++) ptr[i] = bytes[i];");
                sb.AppendLine("            return result;");
                sb.AppendLine("        }");
                sb.AppendLine("    }");
                sb.AppendLine();
            }

            foreach (BehaviourInfo b in syncBehaviours)
            {
                if (b.SyncFields.Count == 0)
                    continue;

                string structName = GetStructSimpleName(b.CodeQualifiedName) + "Fields";
                sb.AppendLine("    [StructLayout(LayoutKind.Sequential)]");
                sb.AppendLine($"    internal struct {structName}");
                sb.AppendLine("    {");
                foreach (SyncFieldInfo field in b.SyncFields)
                {
                    sb.AppendLine($"        public {GetStructFieldType(field.TypeName)} {field.Name};");
                }
                sb.AppendLine("    }");
                sb.AppendLine();
            }

            sb.AppendLine("    internal static class ScriptSync");
            sb.AppendLine("    {");
            sb.AppendLine("        private static byte[] WriteDynamic(Action<BinaryWriter> writeValue)");
            sb.AppendLine("        {");
            sb.AppendLine("            using var ms = new MemoryStream();");
            sb.AppendLine("            using var writer = new BinaryWriter(ms);");
            sb.AppendLine("            writeValue(writer);");
            sb.AppendLine("            writer.Flush();");
            sb.AppendLine("            return ms.ToArray();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");

            foreach (BehaviourInfo b in syncBehaviours)
            {
                string structName = GetStructSimpleName(b.CodeQualifiedName) + "Fields";

                // The overlay struct keeps EVERY fixed field so the blob size and
                // the reference-field offsets stay byte-identical to the FieldScanner
                // layout. Dispatch, however, only copies the reference fields: the
                // Tier-1 value fields are woven into blob-backed properties and are
                // never copied in or out of the blob here.
                List<SyncFieldInfo> refSyncFields = b.SyncFields.Where(IsReferenceSyncField).ToList();

                string blobSizeExpr = b.SyncFields.Count > 0 ? $"Unsafe.SizeOf<{structName}>()" : "0";
                sb.AppendLine($"            SyncRegistry.Register(0x{b.TypeId:X16}UL, {blobSizeExpr},");
                sb.AppendLine("                static (obj, ptr) => { unsafe {");
                sb.AppendLine($"                    var b = ({b.CodeQualifiedName})obj;");
                if (refSyncFields.Count > 0)
                {
                    sb.AppendLine($"                    ref var blob = ref Unsafe.AsRef<{structName}>((void*)ptr);");
                    foreach (SyncFieldInfo field in refSyncFields)
                    {
                        string valueExpr = GetFieldValueExpression("b", field);
                        if (field.TypeName == "bool")
                        {
                            sb.AppendLine($"                    blob.{field.Name} = (byte)({valueExpr} ? 1 : 0);");
                        }
                        else if (field.TypeName == "assetRef")
                        {
                            sb.AppendLine($"                    blob.{field.Name} = ScriptAssetRefBlob.FromGuid({valueExpr}.Id.Value);");
                        }
                        else if (field.TypeName == "nodeRef")
                        {
                            // Store the target node's NodeId Guid (Guid.Empty when null/dead).
                            sb.AppendLine($"                    {{ var __n = {valueExpr}; blob.{field.Name} = ScriptAssetRefBlob.FromGuid((__n != null && __n.IsAlive) ? __n.Id.Value : System.Guid.Empty); }}");
                        }
                        else if (field.TypeName == "componentRef")
                        {
                            // Store the OWNING node's NodeId Guid (Guid.Empty when null/dead).
                            sb.AppendLine($"                    {{ var __c = {valueExpr}; blob.{field.Name} = ScriptAssetRefBlob.FromGuid((__c != null && __c.IsAlive) ? __c.Node.Id.Value : System.Guid.Empty); }}");
                        }
                        else if (field.IsEnum)
                        {
                            sb.AppendLine($"                    blob.{field.Name} = ({field.TypeName}){valueExpr};");
                        }
                        else
                        {
                            sb.AppendLine($"                    blob.{field.Name} = {valueExpr};");
                        }
                    }
                }
                foreach (SerializableFieldInfo field in b.DynamicFields)
                {
                    EmitDynamicWriteField(sb, "                    ", "b", b.TypeId, field);
                }
                sb.AppendLine("                }},");
                sb.AppendLine("                static (ptr, obj) => { unsafe {");
                sb.AppendLine($"                    var b = ({b.CodeQualifiedName})obj;");
                if (refSyncFields.Count > 0)
                {
                    sb.AppendLine($"                    ref readonly var blob = ref Unsafe.AsRef<{structName}>((void*)ptr);");
                    foreach (SyncFieldInfo field in refSyncFields)
                    {
                        if (field.TypeName == "bool")
                        {
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, $"blob.{field.Name} != 0"));
                        }
                        else if (field.TypeName == "assetRef")
                        {
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, $"{field.AssetRefTypeName}.From(blob.{field.Name}.ToGuid())"));
                        }
                        else if (field.TypeName == "nodeRef")
                        {
                            // Resolve the stored NodeId via World.TryGetNode (null when empty/dangling).
                            sb.AppendLine($"                    {{ var __g = blob.{field.Name}.ToGuid(); global::Acacia.Engine.Node? __node = null; if (__g != System.Guid.Empty) global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out __node);");
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, "__node") + " }");
                        }
                        else if (field.TypeName == "componentRef")
                        {
                            // Resolve the owning node, then node.TryGet<T> for the component.
                            sb.AppendLine($"                    {{ var __g = blob.{field.Name}.ToGuid(); {field.RefComponentTypeName}? __comp = null; if (__g != System.Guid.Empty && global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out var __node) && __node != null) __node.TryGet<{field.RefComponentTypeName}>(out __comp);");
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, "__comp") + " }");
                        }
                        else if (field.IsEnum)
                        {
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, $"({field.EnumTypeName})blob.{field.Name}"));
                        }
                        else
                        {
                            sb.AppendLine(GetSetFieldStatement("                    ", "b", field, $"blob.{field.Name}"));
                        }
                    }
                }
                foreach (SerializableFieldInfo field in b.DynamicFields)
                {
                    EmitDynamicReadField(sb, "                    ", "b", b.TypeId, field);
                }
                sb.AppendLine("                }});");
            }

            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static void EmitDynamicWriteField(StringBuilder sb, string indent, string varName, ulong typeId, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}ScriptRuntime.SetDynamicField({varName}.Entity, 0x{typeId:X16}UL, \"{f.Name}\", DynamicFieldEncoding.Binary, WriteDynamic(tw => {{");
            EmitDynamicRawWriteBody(sb, indent + "    ", varName, f);
            sb.AppendLine($"{indent}}}));");
        }

        private static void EmitDynamicRawWriteBody(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                {
                    string elemWrite = GetElementWriteExpression("__arr[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
                    sb.AppendLine($"{indent}var __arr = {GetFieldValueExpression(varName, f)};");
                    sb.AppendLine($"{indent}if (__arr == null) {{ tw.Write(-1); }}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    tw.Write(__arr.Length);");
                    sb.AppendLine($"{indent}    for (int __i = 0; __i < __arr.Length; __i++)");
                    sb.AppendLine($"{indent}        {elemWrite};");
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                case "list":
                {
                    string elemWrite = GetElementWriteExpression("__lst[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
                    sb.AppendLine($"{indent}var __lst = {GetFieldValueExpression(varName, f)};");
                    sb.AppendLine($"{indent}if (__lst == null) {{ tw.Write(-1); }}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    tw.Write(__lst.Count);");
                    sb.AppendLine($"{indent}    for (int __i = 0; __i < __lst.Count; __i++)");
                    sb.AppendLine($"{indent}        {elemWrite};");
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                case "dictionary":
                {
                    string keyWrite = GetElementWriteExpression("__kv.Key", f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
                    string valWrite = GetElementWriteExpression("__kv.Value", f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
                    sb.AppendLine($"{indent}var __d = {GetFieldValueExpression(varName, f)};");
                    sb.AppendLine($"{indent}if (__d == null) {{ tw.Write(-1); }}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    tw.Write(__d.Count);");
                    sb.AppendLine($"{indent}    foreach (var __kv in __d) {{");
                    sb.AppendLine($"{indent}        {keyWrite};");
                    sb.AppendLine($"{indent}        {valWrite};");
                    sb.AppendLine($"{indent}    }}");
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                default:
                {
                    string writeExpr = GetWriteExpression(varName, f);
                    sb.AppendLine($"{indent}{writeExpr};");
                    break;
                }
            }
        }

        private static void EmitDynamicReadField(StringBuilder sb, string indent, string varName, ulong typeId, SerializableFieldInfo f)
        {
            string suffix = SanitizeIdentifier(f.Name);
            sb.AppendLine($"{indent}if (ScriptRuntime.TryGetDynamicField({varName}.Entity, 0x{typeId:X16}UL, \"{f.Name}\", out var __enc_{suffix}, out var __bytes_{suffix}) && __enc_{suffix} == DynamicFieldEncoding.Binary)");
            sb.AppendLine($"{indent}{{");
            sb.AppendLine($"{indent}    using var __ms_{suffix} = new MemoryStream(__bytes_{suffix});");
            sb.AppendLine($"{indent}    using var r = new BinaryReader(__ms_{suffix});");
            EmitDynamicRawReadBody(sb, indent + "    ", varName, f);
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitDynamicRawReadBody(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                {
                    string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
                    sb.AppendLine($"{indent}int __c = r.ReadInt32();");
                    sb.AppendLine($"{indent}if (__c < 0) {{");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "null"));
                    sb.AppendLine($"{indent}}}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    var __value = new {f.ElementTypeName}[__c];");
                    sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                    sb.AppendLine($"{indent}        __value[__i] = {elemRead};");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "__value"));
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                case "list":
                {
                    string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
                    sb.AppendLine($"{indent}int __c = r.ReadInt32();");
                    sb.AppendLine($"{indent}if (__c < 0) {{");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "null"));
                    sb.AppendLine($"{indent}}}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.List<{f.ElementTypeName}>(__c);");
                    sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                    sb.AppendLine($"{indent}        __value.Add({elemRead});");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "__value"));
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                case "dictionary":
                {
                    string keyRead = GetElementReadExpression(f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
                    string valRead = GetElementReadExpression(f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
                    sb.AppendLine($"{indent}int __c = r.ReadInt32();");
                    sb.AppendLine($"{indent}if (__c < 0) {{");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "null"));
                    sb.AppendLine($"{indent}}}");
                    sb.AppendLine($"{indent}else {{");
                    sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.Dictionary<{f.KeyTypeName}, {f.ValueTypeName}>(__c);");
                    sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++) {{");
                    sb.AppendLine($"{indent}        var __k = {keyRead};");
                    sb.AppendLine($"{indent}        var __v = {valRead};");
                    sb.AppendLine($"{indent}        __value[__k] = __v;");
                    sb.AppendLine($"{indent}    }}");
                    sb.AppendLine(GetSetFieldStatement(indent + "    ", varName, f, "__value"));
                    sb.AppendLine($"{indent}}}");
                    break;
                }
                default:
                {
                    string readExpr = GetReadExpression(f);
                    sb.AppendLine(GetSetFieldStatement(indent, varName, f, readExpr));
                    break;
                }
            }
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
                CollectSerializableTypes(b.SerializableFields, serializableTypes);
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
                foreach (SyncFieldInfo field in b.SyncFields)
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
            sb.Append("{\"schemaVersion\":1,\"types\":[");
            bool firstType = true;
            foreach (BehaviourInfo behaviour in behaviours)
            {
                if (behaviour.SyncFields.Count == 0 && behaviour.DynamicFields.Count == 0)
                    continue;

                if (!firstType)
                    sb.Append(',');
                firstType = false;

                sb.Append('{');
                AppendJsonProperty(sb, "fullName", behaviour.FullyQualifiedName);
                sb.Append(",\"typeId\":");
                sb.Append(behaviour.TypeId.ToString(CultureInfo.InvariantCulture));
                sb.Append(",\"fixedFields\":[");
                for (int i = 0; i < behaviour.SyncFields.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    SyncFieldInfo field = behaviour.SyncFields[i];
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
                    sb.Append('}');
                }
                sb.Append("]}");
            }
            sb.Append("]}");
            return sb.ToString();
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
                sb.Append('{');
                AppendJsonProperty(sb, "name", field.Name);
                sb.Append(",\"field_type\":");
                sb.Append(GetComponentSchemaFieldTypeJson(field));
                sb.Append(",\"default_value\":");
                sb.Append(GetDefaultValueJson(field));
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
                sb.Append('{');
                AppendJsonProperty(sb, "name", field.Name);
                sb.Append(',');
                AppendJsonProperty(sb, "displayName", DisplayNameFromField(field.Name));
                sb.Append(",\"ty\":");
                sb.Append(GetDescriptorFieldTypeJson(field));
                sb.Append(",\"defaultValue\":");
                sb.Append(GetDefaultValueJson(field));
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
                    return "\"NodeRef\"";
                case "componentRef":
                    return "{\"ComponentRef\":" + JsonString(GetSimpleName(field.TypeName)) + "}";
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
                    return "{\"kind\":\"array\",\"element\":" + GetDescriptorElementTypeJson(field.ElementCategory, field.ElementTypeName) + "}";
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
                    return "{\"kind\":\"nodeRef\"}";
                case "componentRef":
                    return "{\"kind\":\"componentRef\",\"componentType\":" + JsonString(GetSimpleName(field.TypeName)) + "}";
                default:
                    return "{\"kind\":\"string\"}";
            }
        }

        private static string GetDescriptorElementTypeJson(string? category, string? typeName)
        {
            SerializableFieldInfo pseudo = new SerializableFieldInfo("element", typeName ?? "string", category ?? "string");
            return GetDescriptorFieldTypeJson(pseudo);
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
                    return "\"\"";
                case "Vector2":
                    return "[0.0,0.0]";
                case "Vector3":
                    return "[0.0,0.0,0.0]";
                case "Vector4":
                case "Color":
                case "Color32":
                    return "[0.0,0.0,0.0,0.0]";
                case "Quaternion":
                    return "[0.0,0.0,0.0,1.0]";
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

        private static void AppendStringArrayJson(StringBuilder sb, List<string> values)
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

    internal sealed class SyncFieldInfo
    {
        public string Name { get; }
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

        public SyncFieldInfo(
            string name,
            string typeName,
            string? enumTypeName = null,
            string? assetRefTypeName = null,
            string? refComponentTypeName = null,
            bool isEnum = false,
            bool useAccessor = false)
        {
            Name = name;
            TypeName = typeName;
            EnumTypeName = enumTypeName;
            AssetRefTypeName = assetRefTypeName;
            RefComponentTypeName = refComponentTypeName;
            IsEnum = isEnum;
            UseAccessor = useAccessor;
        }
    }

    internal sealed class SerializableFieldInfo
    {
        public string Name { get; }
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
        public bool UseAccessor { get; }

        public SerializableFieldInfo(string name, string typeName, string category,
            string? elementTypeName = null, string? elementCategory = null,
            string? keyTypeName = null, string? keyCategory = null,
            string? valueTypeName = null, string? valueCategory = null,
            string? enumUnderlyingType = null,
            string? elementEnumUnderlyingType = null,
            string? keyEnumUnderlyingType = null,
            string? valueEnumUnderlyingType = null,
            List<string>? enumVariants = null,
            List<SerializableFieldInfo>? subFields = null,
            List<SerializableFieldInfo>? elementSubFields = null,
            List<SerializableFieldInfo>? keySubFields = null,
            List<SerializableFieldInfo>? valueSubFields = null,
            List<FieldAttributeData>? attributes = null,
            string? assetTypeName = null,
            string? assetTypeDisplayName = null,
            bool useAccessor = false)
        {
            Name = name;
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
            SubFields = subFields;
            ElementSubFields = elementSubFields;
            KeySubFields = keySubFields;
            ValueSubFields = valueSubFields;
            Attributes = attributes ?? new List<FieldAttributeData>();
            AssetTypeName = assetTypeName;
            AssetTypeDisplayName = assetTypeDisplayName;
            UseAccessor = useAccessor;
        }
    }

    internal sealed class BehaviourInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public string AccessibilityKeyword { get; }
        public ulong TypeId { get; }
        public byte CallbackMask { get; }
        public int ExecutionOrder { get; }
        public string Dimension { get; }
        public List<SyncFieldInfo> SyncFields { get; }
        public List<SerializableFieldInfo> DynamicFields { get; }
        public List<SerializableFieldInfo> SerializableFields { get; }
        public Location? Location { get; }
        public List<ulong> RequiredComponentTypeIds { get; }
        public List<string> RequiredComponentNames { get; }
        public bool DisallowMultiple { get; }
        public bool IsPartial { get; }

        public BehaviourInfo(string fullyQualifiedName, string codeQualifiedName, string accessibilityKeyword, ulong typeId, byte callbackMask, int executionOrder, string dimension, List<SyncFieldInfo> syncFields, List<SerializableFieldInfo> dynamicFields, List<SerializableFieldInfo> serializableFields, bool isPartial, Location? location = null, List<ulong>? requiredComponentTypeIds = null, List<string>? requiredComponentNames = null, bool disallowMultiple = false)
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            AccessibilityKeyword = accessibilityKeyword;
            TypeId = typeId;
            CallbackMask = callbackMask;
            ExecutionOrder = executionOrder;
            Dimension = dimension;
            SyncFields = syncFields;
            DynamicFields = dynamicFields;
            SerializableFields = serializableFields;
            Location = location;
            RequiredComponentTypeIds = requiredComponentTypeIds ?? new List<ulong>();
            RequiredComponentNames = requiredComponentNames ?? new List<string>();
            DisallowMultiple = disallowMultiple;
            IsPartial = isPartial;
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

    internal sealed class SyncFieldViolation : IEquatable<SyncFieldViolation>
    {
        public string ClassName { get; }
        public List<SyncFieldViolationEntry> Fields { get; }
        public Location Location { get; }

        public SyncFieldViolation(string className, List<SyncFieldViolationEntry> fields, Location location)
        {
            ClassName = className;
            Fields = fields;
            Location = location;
        }

        public bool Equals(SyncFieldViolation? other)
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

        public override bool Equals(object? obj) => Equals(obj as SyncFieldViolation);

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

    internal sealed class SyncFieldViolationEntry : IEquatable<SyncFieldViolationEntry>
    {
        public string FieldName { get; }
        public string TypeName { get; }

        public SyncFieldViolationEntry(string fieldName, string typeName)
        {
            FieldName = fieldName;
            TypeName = typeName;
        }

        public bool Equals(SyncFieldViolationEntry? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName && TypeName == other.TypeName;
        }

        public override bool Equals(object? obj) => Equals(obj as SyncFieldViolationEntry);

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
