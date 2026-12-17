using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// ACASER003 for each old name <c>[FormerlyNamed]</c> gives that something else already
        /// has, or that an earlier declaration claims: on a stored field, another stored field of
        /// the type; on a type, another type declared in the compilation or in an assembly it
        /// references; on an enum member, another member. A read leaves such a name out, so the
        /// trees it names would not load.
        /// </summary>
        private static IEnumerable<Diagnostic> FormerNameDiagnostics(
            Compilation compilation,
            IEnumerable<ObjectModel> objects
        )
        {
            var diagnostics = new List<Diagnostic>();
            var reported = new HashSet<string>(StringComparer.Ordinal);
            foreach (
                ObjectModel model in objects
                    .Where(model => model.Owned)
                    .OrderBy(model => model.Canonical, StringComparer.Ordinal)
            )
            {
                Location fallback = SourceLocation(model.Symbol);
                CheckClaims(
                    model.Fields.Select(field => field.Symbol).ToList(),
                    field => field.Name,
                    FieldModel.KeyOf,
                    (field, name) =>
                    {
                        if (reported.Add(field.ToDisplayString() + "\u001f" + name))
                            diagnostics.Add(FormerNameInUse(field, fallback, name));
                    }
                );
            }

            List<INamedTypeSymbol> types = BehaviourRegistrationGenerator
                .TreeReferenceModel.CompilationTypes(compilation)
                .OrderBy(type => type.CanonicalName(), StringComparer.Ordinal)
                .ToList();
            var claimed = new HashSet<string>(StringComparer.Ordinal);
            CheckClaims(
                types,
                Head,
                name => name,
                (type, name) =>
                {
                    claimed.Add(type.ToDisplayString() + "\u001f" + name);
                    diagnostics.Add(FormerNameInUse(type, Location.None, name));
                }
            );
            foreach (INamedTypeSymbol type in types)
            {
                foreach (
                    string name in GeneratorTypes.FormerNames(type.OriginalDefinition).Distinct(StringComparer.Ordinal)
                )
                {
                    if (
                        !claimed.Contains(type.ToDisplayString() + "\u001f" + name)
                        && IsReferencedTypeName(compilation, name)
                    )
                        diagnostics.Add(FormerNameInUse(type, Location.None, name));
                }
            }
            foreach (INamedTypeSymbol type in types.Where(type => type.TypeKind == TypeKind.Enum))
            {
                CheckClaims(
                    type.GetMembers().OfType<IFieldSymbol>().Where(member => member.IsConst).ToList(),
                    member => member.Name,
                    name => name,
                    (member, name) => diagnostics.Add(FormerNameInUse(member, Location.None, name))
                );
            }
            return diagnostics;
        }

        /// <summary>
        /// Calls <paramref name="conflict"/> for each old name of a declaration in
        /// <paramref name="declarations"/> that another one has or that an earlier one claims,
        /// in the order the generated reads try them. Names compare by <paramref name="keyOf"/>,
        /// the stored form of a name.
        /// </summary>
        private static void CheckClaims<T>(
            List<T> declarations,
            Func<T, string> nameOf,
            Func<string, string> keyOf,
            Action<T, string> conflict
        )
            where T : ISymbol
        {
            var taken = new HashSet<string>(
                declarations.Select(declaration => keyOf(nameOf(declaration))),
                StringComparer.Ordinal
            );
            foreach (T declaration in declarations)
            {
                string own = keyOf(nameOf(declaration));
                foreach (
                    string name in GeneratorTypes
                        .FormerNames(declaration.OriginalDefinition)
                        .Distinct(StringComparer.Ordinal)
                )
                {
                    string key = keyOf(name);
                    if (key != own && !taken.Add(key))
                        conflict(declaration, name);
                }
            }
        }

        /// <summary>
        /// True when a type in an assembly <paramref name="compilation"/> references has the full
        /// name <paramref name="name"/>, of any generic arity.
        /// </summary>
        private static bool IsReferencedTypeName(Compilation compilation, string name)
        {
            string[] parts = name.Split('.');
            IEnumerable<INamespaceOrTypeSymbol> scopes = new INamespaceOrTypeSymbol[] { compilation.GlobalNamespace };
            for (int i = 0; i < parts.Length - 1; i++)
            {
                string part = parts[i];
                scopes = scopes.SelectMany(scope => scope.GetMembers(part).OfType<INamespaceOrTypeSymbol>()).ToList();
            }
            return scopes
                .SelectMany(scope => scope.GetTypeMembers(parts[parts.Length - 1]))
                .Any(type => !SymbolEqualityComparer.Default.Equals(type.ContainingAssembly, compilation.Assembly));
        }

        private static Diagnostic FormerNameInUse(ISymbol symbol, Location fallback, string name)
        {
            Location location = SourceLocation(symbol);
            string kind = symbol switch
            {
                INamedTypeSymbol => "type",
                IFieldSymbol { ContainingType: { TypeKind: TypeKind.Enum } } => "enum member",
                _ => "field",
            };
            return Diagnostic.Create(
                SerializationDiagnostics.FormerNameInUseRule,
                location == Location.None ? fallback : location,
                name,
                kind
            );
        }

        /// <summary>
        /// The full name of <paramref name="type"/> without type arguments, as an old full name gives one.
        /// </summary>
        private static string Head(INamedTypeSymbol type)
        {
            if (type.ContainingType != null)
                return Head(type.ContainingType) + "." + type.Name;
            INamespaceSymbol? ns = type.ContainingNamespace;
            return ns == null || ns.IsGlobalNamespace ? type.Name : ns.ToDisplayString() + "." + type.Name;
        }
    }
}
