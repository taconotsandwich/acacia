using System.Linq.Expressions;
using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// A script whose own assembly names its fields in expression trees, the way
/// an inspector editor next to it addresses them: the compiler emits a field
/// token for each, which the weave must point at the field's property.
/// </summary>
public abstract class ExpressionSelectorScript : AcaciaScript
{
    public int Count;

    public int[]? Points;

    public static Expression<Func<ExpressionSelectorScript, int>> CountSelector() =>
        script => script.Count;

    public static Expression<Func<ExpressionSelectorScript, int>> PointSelector() =>
        script => script.Points![0];
}
