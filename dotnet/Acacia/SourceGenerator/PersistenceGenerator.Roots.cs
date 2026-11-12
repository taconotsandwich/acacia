using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public sealed partial class PersistenceGenerator
    {
        /// <summary>
        /// Why <paramref name="type"/> cannot be a save or options root, or null when it can: the
        /// generated code must name it, the tree codec stores only <c>[Serializable]</c> types,
        /// and loading creates the root through its parameterless constructor.
        /// </summary>
        private static string? RootProblem(INamedTypeSymbol type, Compilation compilation, out DiagnosticDescriptor rule)
        {
            if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
            {
                rule = InaccessibleTypeRule;
                return "generated code cannot name the type";
            }
            if (!GeneratorTypes.HasSerializableAttribute(type))
            {
                rule = SerializableTypeRule;
                return "the type must be marked [Serializable]";
            }
            if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
            {
                rule = UnsupportedTypeRule;
                return "the type needs an accessible parameterless constructor";
            }
            rule = UnsupportedTypeRule;
            return null;
        }
    }
}
