using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed partial class ReferenceModelBuilder
        {
            private List<INamedTypeSymbol>? _foreignCandidates;
            private readonly Dictionary<string, INamedTypeSymbol> _implementerNames = new Dictionary<
                string,
                INamedTypeSymbol
            >(StringComparer.Ordinal);

            /// <summary>
            /// The types from referenced assemblies that may implement <paramref name="role"/>:
            /// public, <c>[Serializable]</c>, non-abstract classes in the role's own assembly or
            /// in one that references it. A library opts a type in with <c>[Serializable]</c>;
            /// its other types are not implementations, so they are not reported. A type its own
            /// assembly already wove into an <c>IAcaciaReferenceObject</c> is that assembly's to
            /// register with its full layout, so it is not described again here.
            /// </summary>
            private IEnumerable<INamedTypeSymbol> ForeignImplementationCandidates(ITypeSymbol role)
            {
                IAssemblySymbol? roleAssembly = role.OriginalDefinition.ContainingAssembly;
                if (roleAssembly == null)
                    return Enumerable.Empty<INamedTypeSymbol>();
                _foreignCandidates ??= CollectForeignCandidates();
                return _foreignCandidates.Where(candidate =>
                    SymbolEqualityComparer.Default.Equals(candidate.ContainingAssembly, roleAssembly)
                    || candidate.ContainingAssembly.Modules.Any(module =>
                        module.ReferencedAssemblySymbols.Contains(roleAssembly, SymbolEqualityComparer.Default)
                    )
                );
            }

            private List<INamedTypeSymbol> CollectForeignCandidates()
            {
                var candidates = new List<INamedTypeSymbol>();
                foreach (IAssemblySymbol assembly in _compilation.SourceModule.ReferencedAssemblySymbols)
                {
                    if (GeneratorTypes.IsFrameworkAssembly(assembly))
                        continue;
                    foreach (INamedTypeSymbol type in EnumerateCompilationTypes(assembly.GlobalNamespace))
                    {
                        if (
                            type.TypeKind == TypeKind.Class
                            && !type.IsAbstract
                            && !type.IsStatic
                            && IsEffectivelyPublic(type)
                            && GeneratorTypes.HasSerializableAttribute(type)
                            && !IsWovenReferenceObject(type)
                        )
                        {
                            candidates.Add(type);
                        }
                    }
                }
                return candidates;
            }

            /// <summary>
            /// True, after reporting it, when an accepted implementation from another assembly
            /// already has <paramref name="candidateName"/>: both would hash to one type id, and
            /// generated code could not name either. The accepted one is withdrawn as well.
            /// </summary>
            private bool HasNameConflict(
                IFieldSymbol field,
                INamedTypeSymbol candidate,
                string candidateName,
                List<ReferenceImplementerInfo> implementers
            )
            {
                if (
                    !_implementerNames.TryGetValue(candidateName, out INamedTypeSymbol? accepted)
                    || SymbolEqualityComparer.Default.Equals(accepted, candidate)
                )
                {
                    return false;
                }
                ReportUnsupported(
                    field,
                    $"implementation name '{candidateName}' is declared by both assembly "
                        + $"'{accepted.ContainingAssembly?.Name}' and assembly '{candidate.ContainingAssembly?.Name}'; "
                        + "one canonical name, and so one type id, must name one type",
                    SourceLocation(candidate) ?? SourceLocation(accepted)
                );
                _queuedTypes.Remove(accepted);
                implementers.RemoveAll(implementer =>
                    string.Equals(implementer.FullyQualifiedName, candidateName, StringComparison.Ordinal)
                );
                return true;
            }

            /// <summary>
            /// True, after reporting it, when <paramref name="candidate"/> comes from another
            /// assembly and stores a field its generated storage cannot hold: the consumer copies
            /// the public fields between the type and its storage, which carries value and
            /// string fields only.
            /// </summary>
            private bool HasUnstorableForeignField(IFieldSymbol field, INamedTypeSymbol candidate, string candidateName)
            {
                if (!IsForeign(candidate))
                    return false;
                foreach (
                    IFieldSymbol stored in GeneratorFields.Collect(candidate, _compilation.Assembly, baseFirst: true)
                )
                {
                    if (IsForeignStorable(stored))
                        continue;
                    ReportUnsupported(
                        field,
                        $"implementation '{candidateName}' from assembly '{candidate.ContainingAssembly?.Name}' "
                            + $"stores field '{stored.Name}' of type '{stored.Type.ClrName()}'; an implementation "
                            + "from another assembly can store only value and string fields",
                        SourceLocation(candidate)
                    );
                    return true;
                }
                return false;
            }

            private static bool IsForeignStorable(IFieldSymbol field) =>
                field.Type.SpecialType == SpecialType.System_String
                || (IsFixedNativeField(field) && !HasReferenceAttribute(field));

            private List<ForeignStoredField> ForeignStoredFields(INamedTypeSymbol type) =>
                GeneratorFields
                    .Collect(type, _compilation.Assembly, baseFirst: true)
                    .Select(field => new ForeignStoredField(
                        field.Name,
                        field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        field.Type.IsUnmanagedType
                    ))
                    .ToList();

            private static bool IsWovenReferenceObject(INamedTypeSymbol type) =>
                type.AllInterfaces.Any(contract =>
                    GeneratorTypes.IsEngineType(contract, "Acacia.Engine.CompilerServices", "IAcaciaReferenceObject")
                );

            private bool IsForeign(INamedTypeSymbol type) =>
                !SymbolEqualityComparer.Default.Equals(
                    type.OriginalDefinition.ContainingAssembly,
                    _compilation.Assembly
                );

            private static bool IsEffectivelyPublic(INamedTypeSymbol type)
            {
                for (INamedTypeSymbol? current = type; current != null; current = current.ContainingType)
                {
                    if (current.DeclaredAccessibility != Accessibility.Public)
                        return false;
                }
                return true;
            }

            /// <summary>
            /// The source location of <paramref name="symbol"/>, or null for a type read from metadata.
            /// </summary>
            private static Location? SourceLocation(ISymbol symbol) =>
                symbol.Locations.FirstOrDefault(location => location.IsInSource);
        }
    }
}
