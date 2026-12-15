using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public class AggregateBase<T>
{
    [SerializeField]
    private T _baseValue = default!;

    public T BaseValue => _baseValue;
}
