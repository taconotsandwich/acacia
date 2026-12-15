using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public class AggregateBox<T>
{
    [SerializeField]
    private T _value = default!;

    public T Value => _value;

    public void Set(T value)
    {
        _value = value;
    }
}
