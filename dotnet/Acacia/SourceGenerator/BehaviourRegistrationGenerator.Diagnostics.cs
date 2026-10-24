using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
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
                HasAttribute(field, "NonSerializedAttribute"))
            {
                return false;
            }

            return field.DeclaredAccessibility == Accessibility.Public ||
                HasAttribute(field, "SerializeFieldAttribute");
        }

        private static IEnumerable<IFieldSymbol> GetSerializedScriptFields(INamedTypeSymbol symbol)
        {
            INamedTypeSymbol? current = symbol;
            while (current != null && !IsExactEngineType(current, BehaviourName))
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
            if (HasReferenceAttribute(field))
                return true;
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

        private static bool IsExactEngineType(INamedTypeSymbol? symbol, string name)
        {
            return symbol != null &&
                symbol.Name == name &&
                symbol.ContainingNamespace?.ToDisplayString() == "Acacia.Engine" &&
                symbol.ContainingAssembly?.Name == "Acacia.Engine";
        }

        private static bool IsExactSystemType(INamedTypeSymbol? symbol, string name)
        {
            if (symbol == null || symbol.Name != name ||
                symbol.ContainingNamespace?.ToDisplayString() != "System")
            {
                return false;
            }
            string? assembly = symbol.ContainingAssembly?.Name;
            return assembly is "System.Private.CoreLib" or "System.Runtime" or "mscorlib" or "netstandard";
        }

        private static bool HasAttribute(IFieldSymbol field, string attributeName)
        {
            foreach (AttributeData attr in field.GetAttributes())
            {
                bool matches = attributeName switch
                {
                    "NonSerializedAttribute" =>
                        IsExactSystemType(attr.AttributeClass, "NonSerializedAttribute"),
                    "SerializeFieldAttribute" =>
                        IsExactEngineType(attr.AttributeClass, "SerializeFieldAttribute"),
                    _ => false,
                };
                if (matches)
                {
                    return true;
                }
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

        private const ushort CB_AWAKE = 1 << 0;
        private const ushort CB_START = 1 << 1;
        private const ushort CB_UPDATE = 1 << 2;
        private const ushort CB_FIXED = 1 << 3;
        private const ushort CB_LATE = 1 << 4;
        private const ushort CB_ON_ENABLE = 1 << 5;
        private const ushort CB_ON_DISABLE = 1 << 6;
        private const ushort CB_DESTROY = 1 << 7;
        private const ushort CB_APPLICATION_QUIT = 1 << 8;
        private const ushort CB_APPLICATION_FOCUS_GAINED = 1 << 9;
        private const ushort CB_APPLICATION_FOCUS_LOST = 1 << 10;

        private static ushort ComputeCallbackMask(INamedTypeSymbol symbol)
        {
            ushort mask = 0;
            foreach (INamedTypeSymbol iface in symbol.AllInterfaces)
            {
                if (!IsExactEngineType(iface, iface.Name))
                    continue;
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
                    case "IOnApplicationQuit": mask |= CB_APPLICATION_QUIT; break;
                    case "IOnApplicationFocusGained": mask |= CB_APPLICATION_FOCUS_GAINED; break;
                    case "IOnApplicationFocusLost": mask |= CB_APPLICATION_FOCUS_LOST; break;
                }
            }
            return mask;
        }

        internal static bool InheritsFrom(INamedTypeSymbol symbol, string baseName)
        {
            INamedTypeSymbol? current = symbol.BaseType;
            while (current != null)
            {
                if (IsExactEngineType(current, baseName))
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
                if (IsExactEngineType(iface, iface.Name) &&
                    InterfaceConstraints.TryGetValue(iface.Name, out string? requiredBase))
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

        private static List<ReferenceTypeInfo> DedupReferenceTypes(
            IReadOnlyList<BehaviourInfo> behaviours)
        {
            var referenceTypes = new List<ReferenceTypeInfo>();
            var seenNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (BehaviourInfo behaviour in behaviours)
            {
                foreach (ReferenceTypeInfo item in behaviour.ReferenceTypes)
                {
                    if (!seenNames.Add(item.FullyQualifiedName))
                        continue;
                    referenceTypes.Add(item);
                }
            }
            referenceTypes.Sort((left, right) =>
                StringComparer.Ordinal.Compare(left.FullyQualifiedName, right.FullyQualifiedName));
            return referenceTypes;
        }

        private static string BuildReferenceFactoryRegistration(
            IReadOnlyList<ReferenceTypeInfo> referenceTypes)
        {
            var sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]");
            sb.AppendLine("    internal static class GeneratedReferenceFactoryRegistration");
            sb.AppendLine("    {");
            foreach (ReferenceTypeInfo referenceType in referenceTypes)
            {
                sb.AppendLine(
                    $"        private static ulong Type_{referenceType.TypeId:X16} => 0UL;");
            }
            if (referenceTypes.Count != 0)
                sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");
            foreach (ReferenceTypeInfo referenceType in referenceTypes)
            {
                sb.AppendLine(
                    $"            ScriptReferenceRuntime.RegisterFactory(0x{referenceType.TypeId:X16}UL, Type_{referenceType.TypeId:X16}, {JsonString(referenceType.FullyQualifiedName)}, static () => new {referenceType.CodeQualifiedName}());");
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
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
            sb.AppendLine("        public static void RegisterReferenceFactories()");
            sb.AppendLine("        {");
            sb.AppendLine("            global::Acacia.Engine.GeneratedReferenceFactoryRegistration.RegisterAll();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public static void RegisterInputLayouts() => global::Acacia.Engine.GeneratedInputProviderRegistration.RegisterLayouts();");
            sb.AppendLine("        public static void RegisterInputProviders() => global::Acacia.Engine.GeneratedInputProviderRegistration.RegisterAll();");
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

    }
}
