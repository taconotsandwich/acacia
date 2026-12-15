using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public sealed partial class PersistenceGenerator
    {
        private sealed class PersistenceRoot
        {
            public PersistenceRoot(INamedTypeSymbol type, bool isOptions)
            {
                Type = type;
                IsOptions = isOptions;
            }

            public INamedTypeSymbol Type { get; }
            public bool IsOptions { get; }
        }

        // Finds why a save or options root cannot be stored. The generated code must name the root,
        // the tree codec stores only [Serializable] types, and loading creates the root through its
        // parameterless constructor. A root declared in this compilation must also have a tree
        // codec: the compilation's tree codec model says which field leaves it without one. A root
        // from another assembly gets its codec there.
        private sealed class RootChecker
        {
            private readonly Compilation _compilation;
            private Dictionary<ISymbol, TreeCodecGenerator.ObjectModel>? _objects;

            public RootChecker(Compilation compilation)
            {
                _compilation = compilation;
            }

            public Diagnostic? Check(PersistenceRoot root)
            {
                INamedTypeSymbol type = root.Type;
                string storage = root.IsOptions ? "an options type" : "a save";
                string? reason = RootProblem(type);
                if (reason != null)
                {
                    return Diagnostic.Create(
                        SerializationDiagnostics.UnstorableTypeRule,
                        type.Locations.FirstOrDefault() ?? Location.None,
                        type.ToDisplayString(),
                        storage,
                        reason
                    );
                }
                TreeCodecGenerator.Problem? problem = Declared(type) ? Objects()[type].Problem : null;
                return problem == null ? null : SerializationDiagnostics.For(problem, type, storage);
            }

            // Why the root itself cannot be stored, or null when only its fields are left to check.
            private string? RootProblem(INamedTypeSymbol type)
            {
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                    return "generated code cannot name the type";
                if (!GeneratorTypes.HasSerializableAttribute(type))
                    return "the type must be marked [Serializable]";
                if (!GeneratorTypes.HasCallableParameterlessConstructor(type, _compilation))
                    return "the type needs an accessible parameterless constructor";
                if (Declared(type) && !Objects().ContainsKey(type))
                    return "the type has no tree codec";
                return null;
            }

            private bool Declared(INamedTypeSymbol type) =>
                SymbolEqualityComparer.Default.Equals(
                    type.OriginalDefinition.ContainingAssembly,
                    _compilation.Assembly
                );

            private Dictionary<ISymbol, TreeCodecGenerator.ObjectModel> Objects()
            {
                if (_objects != null)
                    return _objects;
                var builder = new TreeCodecGenerator.ModelBuilder(_compilation);
                builder.AddRoots();
                builder.Complete();
                builder.Resolve();
                _objects = builder.Objects.ToDictionary<
                    TreeCodecGenerator.ObjectModel,
                    ISymbol,
                    TreeCodecGenerator.ObjectModel
                >(static model => model.Symbol, static model => model, SymbolEqualityComparer.Default);
                return _objects;
            }
        }
    }
}
