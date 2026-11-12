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

            public Diagnostic? Check(INamedTypeSymbol type)
            {
                Location location = type.Locations.FirstOrDefault() ?? Location.None;
                string name = type.ToDisplayString();
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                    return Diagnostic.Create(InaccessibleTypeRule, location, name, "generated code cannot name the type");
                if (!GeneratorTypes.HasSerializableAttribute(type))
                    return Diagnostic.Create(SerializableTypeRule, location, name, "the type must be marked [Serializable]");
                if (!GeneratorTypes.HasCallableParameterlessConstructor(type, _compilation))
                    return Diagnostic.Create(UnsupportedTypeRule, location, name, "the type needs an accessible parameterless constructor");
                if (!SymbolEqualityComparer.Default.Equals(type.OriginalDefinition.ContainingAssembly, _compilation.Assembly))
                    return null;

                if (!Objects().TryGetValue(type, out TreeCodecGenerator.ObjectModel? model))
                    return Diagnostic.Create(UnsupportedTypeRule, location, name, "the type has no tree codec");
                TreeCodecGenerator.Problem? problem = model.Problem;
                if (problem == null)
                    return null;
                Location at = problem.Field?.Locations.FirstOrDefault() ?? location;
                return Diagnostic.Create(Rule(problem.Kind), at, name, problem.Describe());
            }

            private Dictionary<ISymbol, TreeCodecGenerator.ObjectModel> Objects()
            {
                if (_objects != null)
                    return _objects;
                var builder = new TreeCodecGenerator.ModelBuilder(_compilation);
                builder.AddRoots();
                builder.Complete();
                builder.Resolve();
                _objects = builder.Objects.ToDictionary<TreeCodecGenerator.ObjectModel, ISymbol, TreeCodecGenerator.ObjectModel>(
                    static model => model.Symbol,
                    static model => model,
                    SymbolEqualityComparer.Default);
                return _objects;
            }

            private static DiagnosticDescriptor Rule(TreeCodecGenerator.ProblemKind kind)
            {
                switch (kind)
                {
                    case TreeCodecGenerator.ProblemKind.InaccessibleType: return InaccessibleTypeRule;
                    case TreeCodecGenerator.ProblemKind.NeedsSerializable: return SerializableTypeRule;
                    default: return UnsupportedTypeRule;
                }
            }
        }
    }
}
