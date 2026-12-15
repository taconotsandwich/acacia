using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct ReferenceHolder
{
    [Reference]
    public IReferencePayload? Nested;
}
