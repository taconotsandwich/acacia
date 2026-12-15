using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public class AggregateGenericOuter<TOuter>
{
    [Serializable]
    public sealed class Inner<TInner>
    {
        [SerializeField]
        private TOuter _outer = default!;

        [SerializeField]
        private TInner _inner = default!;

        public void Set(TOuter outer, TInner inner)
        {
            _outer = outer;
            _inner = inner;
        }
    }
}
