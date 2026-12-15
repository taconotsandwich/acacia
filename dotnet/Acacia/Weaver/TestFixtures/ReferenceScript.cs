using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class ReferenceScript : AcaciaScript
{
    [Reference]
    public IReferencePayload? Payload;

    [Reference]
    public IReferencePayload[]? Payloads;

    [Reference]
    public List<IReferencePayload>? PayloadList;

    [Reference]
    public HashSet<IReferencePayload>? PayloadSet;

    [Reference]
    public Dictionary<string, IReferencePayload>? PayloadMap;

    [Reference]
    public Dictionary<ReferenceMapKey, IReferencePayload>? AggregateKeyPayloadMap;

    public ReferenceHolder Holder;

    public ReferenceCollectionHolder CollectionHolder;

    public ReferenceHolder[]? Holders;

    public List<ReferenceHolder>? HolderList;

    public Dictionary<string, ReferenceHolder>? HolderMap;

    public HashSet<ReferenceHolder>? HolderSet;

    public ReferenceAggregateCollections AggregateCollections;

    public IReferencePayload? ReadPayload() => Payload;

    public void WritePayload(IReferencePayload? value) => Payload = value;
}
