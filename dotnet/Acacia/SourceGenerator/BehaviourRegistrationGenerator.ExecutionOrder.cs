using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        // Methods use their own attribute; classes use the nearest declared
        // attribute in their base chain. An explicit zero still wins.
        private static int? ExecutionOrder(ISymbol symbol)
        {
            for (ISymbol? current = symbol; current is not null; current = (current as INamedTypeSymbol)?.BaseType)
            {
                foreach (AttributeData attribute in current.GetAttributes())
                {
                    if (
                        GeneratorTypes.IsExactEngineType(attribute.AttributeClass, "ExecutionOrderAttribute")
                        && attribute.ConstructorArguments.Length == 1
                        && attribute.ConstructorArguments[0].Value is int order
                    )
                        return order;
                }
            }
            return null;
        }
    }
}
