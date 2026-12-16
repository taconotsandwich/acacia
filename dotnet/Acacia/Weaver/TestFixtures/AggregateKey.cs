using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateKey
{
    public int Code;

    [SerializeField]
    private float _weight;

    public AggregateKey(int code, float weight)
    {
        Code = code;
        _weight = weight;
    }

    public readonly float Weight => _weight;
}
