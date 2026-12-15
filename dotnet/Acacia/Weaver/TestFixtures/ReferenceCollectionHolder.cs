using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct ReferenceCollectionHolder
{
    [Reference]
    public List<IReferencePayload>? Items;
}
