using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public sealed class AggregateBoxView : AggregateBoxViewBase
{
    public AggregateBoxView(AggregateBox<int> box)
        : base(box)
    {
    }
}
