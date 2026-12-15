using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public class AggregateBoxViewBase
{
    private readonly AggregateBox<int> _box;

    protected AggregateBoxViewBase(AggregateBox<int> box)
    {
        _box = box;
    }

    public virtual void Mutate(int value)
    {
        _box.Set(value);
    }
}
