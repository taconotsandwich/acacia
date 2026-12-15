using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.IO;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class TwinCheckAnalyzer : DiagnosticAnalyzer
    {
        private const string RustApiFileName = "rust-public-api.tsv";

        private static readonly HashSet<string> ScriptFacingAssemblies = new HashSet<string>(
            new[] { "Acacia.Engine", "Acacia.Editor", "Acacia.Testing" },
            StringComparer.Ordinal);

        private static readonly HashSet<string> LanguageObjectMethods = new HashSet<string>(
            new[]
            {
                "Equals",
                "GetHashCode",
                "ToString",
                "CompareTo",
                "Dispose",
                "DisposeAsync",
                "GetEnumerator",
                "Deconstruct",
                "PrintMembers",
                "<Clone>$",
            },
            StringComparer.Ordinal);

        private static readonly HashSet<string> LanguageObjectProperties = new HashSet<string>(
            new[] { "EqualityContract" },
            StringComparer.Ordinal);

        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(
                DiagnosticDescriptors.MissingRustTwin,
                DiagnosticDescriptors.MissingCSharpTwin);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterCompilationAction(AnalyzeCompilation);
        }

        private static void AnalyzeCompilation(CompilationAnalysisContext context)
        {
            Compilation compilation = context.Compilation;
            string? assemblyName = compilation.AssemblyName;
            if (string.IsNullOrEmpty(assemblyName) || !ScriptFacingAssemblies.Contains(assemblyName!))
            {
                return;
            }

            AdditionalText? apiFile = context.Options.AdditionalFiles.FirstOrDefault(file =>
                string.Equals(Path.GetFileName(file.Path), RustApiFileName, StringComparison.OrdinalIgnoreCase));
            if (apiFile == null)
            {
                return;
            }

            SourceText? text = apiFile.GetText(context.CancellationToken);
            if (text == null)
            {
                return;
            }

            RustApiCatalog catalog = RustApiCatalog.ParseForAssembly(text.ToString(), assemblyName!);
            INamedTypeSymbol? assetBaseType = compilation.GetTypeByMetadataName("Acacia.Engine.Asset");

            var publicTypes = new List<INamedTypeSymbol>();
            CollectPublicTypes(compilation.Assembly.GlobalNamespace, publicTypes);

            var typesByName = new Dictionary<string, List<INamedTypeSymbol>>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (NameConventions.IsExcludedInteropTypeName(type.Name))
                {
                    continue;
                }

                if (!typesByName.TryGetValue(type.Name, out List<INamedTypeSymbol>? list))
                {
                    list = new List<INamedTypeSymbol>();
                    typesByName[type.Name] = list;
                }

                list.Add(type);
            }

            // Detect C# data-enum representations:
            // 1. readonly struct E + public enum EKind
            // 2. abstract record E + sealed record subtypes V : E
            var kindEnumOwners = new Dictionary<INamedTypeSymbol, INamedTypeSymbol>(SymbolEqualityComparer.Default);
            var recordVariantOwners = new Dictionary<INamedTypeSymbol, INamedTypeSymbol>(
                SymbolEqualityComparer.Default);
            var recordVariantsByOwner = new Dictionary<INamedTypeSymbol, List<INamedTypeSymbol>>(
                SymbolEqualityComparer.Default);

            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (type.TypeKind == TypeKind.Enum && type.Name.EndsWith("Kind", StringComparison.Ordinal))
                {
                    string ownerName = type.Name.Substring(0, type.Name.Length - "Kind".Length);
                    if (catalog.TypesByName.TryGetValue(ownerName, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.Kind == "data_enum"
                        && typesByName.TryGetValue(ownerName, out List<INamedTypeSymbol>? owners))
                    {
                        INamedTypeSymbol? readonlyStruct = owners.FirstOrDefault(
                            o => o.TypeKind == TypeKind.Struct && o.IsReadOnly);
                        if (readonlyStruct != null)
                        {
                            kindEnumOwners[type] = readonlyStruct;
                        }
                    }
                }

                if (type.IsRecord && type.IsSealed && type.BaseType != null
                    && type.BaseType.IsRecord && type.BaseType.IsAbstract)
                {
                    INamedTypeSymbol owner = type.BaseType;
                    if (catalog.TypesByName.TryGetValue(owner.Name, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.Kind == "data_enum")
                    {
                        recordVariantOwners[type] = owner;
                        if (!recordVariantsByOwner.TryGetValue(owner, out List<INamedTypeSymbol>? variants))
                        {
                            variants = new List<INamedTypeSymbol>();
                            recordVariantsByOwner[owner] = variants;
                        }

                        variants.Add(type);
                    }
                }
            }

            var matchedRustTypes = new HashSet<string>(StringComparer.Ordinal);
            var rustMatchedMembers = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
            var rustMatchedVariants = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);

            foreach (INamedTypeSymbol csType in publicTypes)
            {
                if (NameConventions.IsExcludedInteropTypeName(csType.Name))
                {
                    continue;
                }

                // Handled through its owning data_enum type.
                if (kindEnumOwners.TryGetValue(csType, out INamedTypeSymbol? structOwner))
                {
                    RustApiCatalog.RustTypeInfo rustEnum = catalog.TypesByName[structOwner.Name];
                    MatchKindEnumVariants(context, csType, rustEnum, rustMatchedVariants);
                    continue;
                }

                if (recordVariantOwners.TryGetValue(csType, out INamedTypeSymbol? recordOwner))
                {
                    RustApiCatalog.RustTypeInfo rustEnum = catalog.TypesByName[recordOwner.Name];
                    MatchRecordVariantType(context, csType, rustEnum, rustMatchedVariants);
                    continue;
                }

                RustApiCatalog.RustTypeInfo? rustType = FindRustTwinType(csType, assetBaseType, catalog);
                if (rustType == null)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(csType),
                        TypeKindLabel(csType),
                        csType.Name));
                    continue;
                }

                matchedRustTypes.Add(rustType.Name);
                if (!rustMatchedMembers.TryGetValue(rustType.Name, out HashSet<string>? matchedMembers))
                {
                    matchedMembers = new HashSet<string>(StringComparer.Ordinal);
                    rustMatchedMembers[rustType.Name] = matchedMembers;
                }

                if (!rustMatchedVariants.TryGetValue(rustType.Name, out HashSet<string>? matchedVariants))
                {
                    matchedVariants = new HashSet<string>(StringComparer.Ordinal);
                    rustMatchedVariants[rustType.Name] = matchedVariants;
                }

                bool hasKindEnum = kindEnumOwners.Values.Any(
                    owner => SymbolEqualityComparer.Default.Equals(owner, csType));
                bool hasRecordVariants = recordVariantsByOwner.ContainsKey(csType);

                MatchTypeMembers(
                    context,
                    compilation,
                    csType,
                    rustType,
                    hasKindEnum,
                    hasRecordVariants,
                    matchedMembers,
                    matchedVariants);
            }

            // Direction 2: Rust -> C# mismatches
            foreach (KeyValuePair<string, RustApiCatalog.RustTypeInfo> kvp in catalog.TypesByName)
            {
                RustApiCatalog.RustTypeInfo rustType = kvp.Value;
                if (NameConventions.IsExcludedInteropTypeName(rustType.Name))
                {
                    continue;
                }

                if (!matchedRustTypes.Contains(rustType.Name))
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingCSharpTwin,
                        Location.None,
                        rustType.Kind,
                        rustType.Name,
                        rustType.CrateName,
                        assemblyName!));
                    continue;
                }

                HashSet<string> matchedMembers = rustMatchedMembers.TryGetValue(rustType.Name, out HashSet<string>? mm)
                    ? mm
                    : new HashSet<string>(StringComparer.Ordinal);
                HashSet<string> matchedVariants =
                    rustMatchedVariants.TryGetValue(rustType.Name, out HashSet<string>? mv)
                        ? mv
                        : new HashSet<string>(StringComparer.Ordinal);

                foreach (RustApiCatalog.RustMember variant in rustType.Variants)
                {
                    if (!matchedVariants.Contains(variant.Name))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingCSharpTwin,
                            Location.None,
                            "variant",
                            rustType.Name + "::" + variant.Name,
                            variant.CrateName,
                            assemblyName!));
                    }
                }

                foreach (RustApiCatalog.RustMember member in rustType.Members)
                {
                    if (!matchedMembers.Contains(member.Name))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingCSharpTwin,
                            Location.None,
                            member.Kind,
                            rustType.Name + "::" + member.Name,
                            member.CrateName,
                            assemblyName!));
                    }
                }
            }

            foreach (RustApiCatalog.RustMember freeItem in catalog.FreeItems)
            {
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.MissingCSharpTwin,
                    Location.None,
                    freeItem.Kind,
                    freeItem.Name,
                    freeItem.CrateName,
                    assemblyName!));
            }
        }

        private static void MatchKindEnumVariants(
            CompilationAnalysisContext context,
            INamedTypeSymbol kindEnum,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants)
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            foreach (IFieldSymbol member in kindEnum.GetMembers().OfType<IFieldSymbol>())
            {
                if (member.IsImplicitlyDeclared || member.DeclaredAccessibility != Accessibility.Public)
                {
                    continue;
                }

                RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(
                    v => string.Equals(v.Name, member.Name, StringComparison.Ordinal));
                if (rustVariant != null)
                {
                    matched.Add(rustVariant.Name);
                }
                else
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(member),
                        "enum member",
                        kindEnum.Name + "." + member.Name));
                }
            }
        }

        private static void MatchRecordVariantType(
            CompilationAnalysisContext context,
            INamedTypeSymbol variantRecord,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants)
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(
                v => string.Equals(v.Name, variantRecord.Name, StringComparison.Ordinal));
            if (rustVariant != null)
            {
                matched.Add(rustVariant.Name);
            }
            else
            {
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.MissingRustTwin,
                    PrimaryLocation(variantRecord),
                    "record variant",
                    variantRecord.Name));
            }
        }

        private static void MatchTypeMembers(
            CompilationAnalysisContext context,
            Compilation compilation,
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            bool isDataEnumStruct,
            bool isDataEnumAbstractRecord,
            HashSet<string> matchedRustMembers,
            HashSet<string> matchedRustVariants)
        {
            if (csType.TypeKind == TypeKind.Enum)
            {
                foreach (IFieldSymbol enumMember in csType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (enumMember.IsImplicitlyDeclared || enumMember.DeclaredAccessibility != Accessibility.Public)
                    {
                        continue;
                    }

                    RustApiCatalog.RustMember? rustVariant = rustType.Variants.FirstOrDefault(
                        v => string.Equals(v.Name, enumMember.Name, StringComparison.Ordinal));
                    if (rustVariant != null)
                    {
                        matchedRustVariants.Add(rustVariant.Name);
                    }
                    else
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(enumMember),
                            "enum member",
                            csType.Name + "." + enumMember.Name));
                    }
                }

                return;
            }

            var methodFamilies = new Dictionary<string, List<IMethodSymbol>>(StringComparer.Ordinal);
            var ctors = new List<IMethodSymbol>();

            foreach (ISymbol member in csType.GetMembers())
            {
                if (member.IsImplicitlyDeclared || member.DeclaredAccessibility != Accessibility.Public)
                {
                    continue;
                }

                if (member is INamedTypeSymbol)
                {
                    continue;
                }

                if (member is IMethodSymbol method)
                {
                    if (method.MethodKind == MethodKind.Constructor)
                    {
                        if (!TwinForwardingDetector.IsForwardingConstructor(method, compilation))
                        {
                            ctors.Add(method);
                        }

                        continue;
                    }

                    if (method.MethodKind != MethodKind.Ordinary)
                    {
                        continue;
                    }

                    if (IsLanguageObjectMethod(method))
                    {
                        continue;
                    }

                    if (TwinForwardingDetector.IsForwardingOverload(method, compilation))
                    {
                        continue;
                    }

                    if (!methodFamilies.TryGetValue(method.Name, out List<IMethodSymbol>? family))
                    {
                        family = new List<IMethodSymbol>();
                        methodFamilies[method.Name] = family;
                    }

                    family.Add(method);
                    continue;
                }

                if (member is IPropertySymbol prop)
                {
                    if (LanguageObjectProperties.Contains(prop.Name) || prop.IsIndexer)
                    {
                        continue;
                    }

                    if (isDataEnumStruct && string.Equals(prop.Name, "Kind", StringComparison.Ordinal))
                    {
                        continue;
                    }

                    if (isDataEnumStruct && MatchDataEnumFactoryOrField(prop.Name, rustType, matchedRustVariants))
                    {
                        continue;
                    }

                    if (!MatchPropertyToRust(prop, rustType, matchedRustMembers))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(prop),
                            "property",
                            csType.Name + "." + prop.Name));
                    }

                    continue;
                }

                if (member is IFieldSymbol field)
                {
                    if (isDataEnumStruct && MatchDataEnumFactoryOrField(field.Name, rustType, matchedRustVariants))
                    {
                        continue;
                    }

                    if (!MatchFieldOrConstToRust(field.Name, rustType, matchedRustMembers))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(field),
                            field.IsConst ? "constant" : "field",
                            csType.Name + "." + field.Name));
                    }

                    continue;
                }

                if (member is IEventSymbol evt)
                {
                    if (!MatchFieldOrConstToRust(evt.Name, rustType, matchedRustMembers))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(evt),
                            "event",
                            csType.Name + "." + evt.Name));
                    }
                }
            }

            // Match constructors <-> `new` (and `new_<words>` when multiple non-forwarding constructors exist).
            if (ctors.Count > 0 && !isDataEnumAbstractRecord)
            {
                bool matchedAnyNew = false;
                foreach (RustApiCatalog.RustMember rm in rustType.Members)
                {
                    if (rm.Kind == "method"
                        && (rm.Name == "new"
                            || (ctors.Count > 1 && rm.Name.StartsWith("new_", StringComparison.Ordinal))))
                    {
                        matchedRustMembers.Add(rm.Name);
                        matchedAnyNew = true;
                    }
                }

                if (!matchedAnyNew)
                {
                    foreach (IMethodSymbol ctor in ctors)
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(ctor),
                            "constructor",
                            csType.Name + ".ctor"));
                    }
                }
            }

            // Match method families <-> `name` or `name_<words>`.
            foreach (KeyValuePair<string, List<IMethodSymbol>> kvp in methodFamilies)
            {
                string methodName = kvp.Key;
                List<IMethodSymbol> family = kvp.Value;

                if (isDataEnumStruct && MatchDataEnumFactoryOrField(methodName, rustType, matchedRustVariants))
                {
                    continue;
                }

                string norm = NameConventions.NormalizeIdentifierWords(methodName);
                string snake = NameConventions.ToSnakeCase(methodName);
                bool isOverloadFamily = family.Count > 1;
                bool matched = false;

                foreach (RustApiCatalog.RustMember rm in rustType.Members)
                {
                    if (rm.Normalized == norm)
                    {
                        matchedRustMembers.Add(rm.Name);
                        matched = true;
                    }
                    else if (isOverloadFamily
                        && rm.Name.StartsWith(snake + "_", StringComparison.Ordinal))
                    {
                        matchedRustMembers.Add(rm.Name);
                        matched = true;
                    }
                }

                if (!matched)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(family[0]),
                        "method",
                        csType.Name + "." + methodName));
                }
            }
        }

        private static bool MatchDataEnumFactoryOrField(
            string csMemberName,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustVariants)
        {
            if (rustType.Kind != "data_enum")
            {
                return false;
            }

            RustApiCatalog.RustMember? variant = rustType.Variants.FirstOrDefault(
                v => string.Equals(v.Name, csMemberName, StringComparison.Ordinal));
            if (variant != null)
            {
                matchedRustVariants.Add(variant.Name);
                return true;
            }

            string norm = NameConventions.NormalizeIdentifierWords(csMemberName);
            foreach (List<RustApiCatalog.RustMember> fields in rustType.VariantFields.Values)
            {
                if (fields.Any(f => f.Normalized == norm))
                {
                    return true;
                }
            }

            return false;
        }

        private static bool MatchPropertyToRust(
            IPropertySymbol prop,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustMembers)
        {
            string norm = NameConventions.NormalizeIdentifierWords(prop.Name);
            string getNorm = "get" + norm;
            string isNorm = "is" + norm;
            string setNorm = "set" + norm;
            bool hasPublicSetter = prop.SetMethod != null
                && prop.SetMethod.DeclaredAccessibility == Accessibility.Public;

            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Normalized == norm || rm.Normalized == getNorm || rm.Normalized == isNorm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
                else if (hasPublicSetter && rm.Normalized == setNorm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchFieldOrConstToRust(
            string csName,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustMembers)
        {
            string norm = NameConventions.NormalizeIdentifierWords(csName);
            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Normalized == norm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static RustApiCatalog.RustTypeInfo? FindRustTwinType(
            INamedTypeSymbol csType,
            INamedTypeSymbol? assetBaseType,
            RustApiCatalog catalog)
        {
            if (catalog.TypesByName.TryGetValue(csType.Name, out RustApiCatalog.RustTypeInfo? direct))
            {
                return direct;
            }

            if (assetBaseType != null
                && DerivesFrom(csType, assetBaseType)
                && csType.Name.EndsWith("Asset", StringComparison.Ordinal))
            {
                string stripped = csType.Name.Substring(0, csType.Name.Length - "Asset".Length);
                if (catalog.TypesByName.TryGetValue(stripped, out RustApiCatalog.RustTypeInfo? assetTwin))
                {
                    return assetTwin;
                }
            }

            return null;
        }

        private static bool IsLanguageObjectMethod(IMethodSymbol method)
        {
            if (LanguageObjectMethods.Contains(method.Name))
            {
                return true;
            }

            foreach (IMethodSymbol ifaceMethod in method.ExplicitInterfaceImplementations)
            {
                string? ns = ifaceMethod.ContainingType?.ContainingNamespace?.ToDisplayString();
                if (ns != null && ns.StartsWith("System", StringComparison.Ordinal))
                {
                    return true;
                }
            }

            return false;
        }

        private static bool DerivesFrom(INamedTypeSymbol candidate, INamedTypeSymbol baseType)
        {
            INamedTypeSymbol? current = candidate.BaseType;
            while (current != null)
            {
                if (SymbolEqualityComparer.Default.Equals(current, baseType))
                {
                    return true;
                }

                current = current.BaseType;
            }

            return false;
        }

        private static void CollectPublicTypes(INamespaceSymbol ns, List<INamedTypeSymbol> result)
        {
            foreach (INamedTypeSymbol type in ns.GetTypeMembers())
            {
                CollectPublicTypeRecursive(type, result);
            }

            foreach (INamespaceSymbol child in ns.GetNamespaceMembers())
            {
                CollectPublicTypes(child, result);
            }
        }

        private static void CollectPublicTypeRecursive(INamedTypeSymbol type, List<INamedTypeSymbol> result)
        {
            if (type.DeclaredAccessibility != Accessibility.Public || type.IsImplicitlyDeclared)
            {
                return;
            }

            result.Add(type);
            foreach (INamedTypeSymbol nested in type.GetTypeMembers())
            {
                CollectPublicTypeRecursive(nested, result);
            }
        }

        private static Location PrimaryLocation(ISymbol symbol)
        {
            return symbol.Locations.IsEmpty ? Location.None : symbol.Locations[0];
        }

        private static string TypeKindLabel(INamedTypeSymbol type)
        {
            if (type.IsRecord)
            {
                return type.TypeKind == TypeKind.Struct ? "record struct" : "record";
            }

            return type.TypeKind.ToString().ToLowerInvariant();
        }
    }
}
