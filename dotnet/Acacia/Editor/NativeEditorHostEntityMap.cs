using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class NativeEditorHostEntityMap
{
    private readonly Dictionary<string, Entity> _byHostId = new(StringComparer.Ordinal);
    private readonly Dictionary<Entity, string> _byEntity = new();
    private ulong _nextSyntheticEntity = 1;

    public Entity ReferenceForHostId(string hostId)
    {
        if (_byHostId.TryGetValue(hostId, out var existing))
        {
            return existing;
        }

        var entity = new Entity(_nextSyntheticEntity++);
        _byHostId[hostId] = entity;
        _byEntity[entity] = hostId;
        return entity;
    }

    public string HostIdFor(Entity entity) =>
        _byEntity.TryGetValue(entity, out var hostId) ? hostId : entity.ToString();
}
