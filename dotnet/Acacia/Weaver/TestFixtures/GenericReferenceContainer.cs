using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

public static class GenericReferenceContainer<TOuter>
{
    [Serializable]
    public sealed class Payload<TInner> : IReferencePayload
    {
        public int Count = 23;
    }
}
