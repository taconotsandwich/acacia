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
                    SymbolEqualityComparer.Default.Equals(candidate.ContainingAssembly, roleAssembly) ||
                    candidate.ContainingAssembly.Modules.Any(module => module.ReferencedAssemblySymbols.Contains(
                        roleAssembly,
                        SymbolEqualityComparer.Default)));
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
                        if (type.TypeKind == TypeKind.Class &&
                            !type.IsAbstract &&
                            !type.IsStatic &&
                            IsEffectivelyPublic(type) &&
                            GeneratorTypes.HasSerializableAttribute(type) &&
                            !IsWovenReferenceObject(type))
                        {
                            candidates.Add(type);
                        }
                    }
                }
                return candidates;
            }

            private static bool IsWovenReferenceObject(INamedTypeSymbol type) =>
                type.AllInterfaces.Any(contract => GeneratorTypes.IsExactEngineType(contract, "IAcaciaReferenceObject"));

            private bool IsForeign(INamedTypeSymbol type) =>
                !SymbolEqualityComparer.Default.Equals(
                    type.OriginalDefinition.ContainingAssembly,
                    _compilation.Assembly);

            private static bool IsEffectivelyPublic(INamedTypeSymbol type)
            {
                for (INamedTypeSymbol? current = type; current != null; current = current.ContainingType)
                {
                    if (current.DeclaredAccessibility != Accessibility.Public)
                        return false;
                }
                return true;
            }

            /// <summary>The source location of <paramref name="symbol"/>, or null for a type read from metadata.</summary>
            private static Location? SourceLocation(ISymbol symbol) =>
                symbol.Locations.FirstOrDefault(location => location.IsInSource);
        }
    }
}
