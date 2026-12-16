using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class NativeEditorHostEntityMap
{
    private readonly Dictionary<string, EntityRef> _byHostId = new(StringComparer.Ordinal);
    private readonly Dictionary<EntityRef, string> _byEntity = new();
    private ulong _nextSyntheticEntity = 1;

    public EntityRef ReferenceForHostId(string hostId)
    {
        if (_byHostId.TryGetValue(hostId, out var existing))
        {
            return existing;
        }

        var entity = new EntityRef(new Entity { Bits = _nextSyntheticEntity++ });
        _byHostId[hostId] = entity;
        _byEntity[entity] = hostId;
        return entity;
    }

    public string HostIdFor(EntityRef entity) =>
        _byEntity.TryGetValue(entity, out var hostId) ? hostId : entity.ToString();
}
