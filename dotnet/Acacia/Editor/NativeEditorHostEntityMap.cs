using System.Runtime.InteropServices;
using System.Text;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class NativeEditorHostEntityMap
{
    private readonly Dictionary<string, EntityRef> byHostId = new(StringComparer.Ordinal);
    private readonly Dictionary<EntityRef, string> byEntity = new();
    private ulong nextSyntheticEntity = 1;

    public EntityRef ReferenceForHostId(string hostId)
    {
        if (byHostId.TryGetValue(hostId, out var existing))
        {
            return existing;
        }

        var entity = new EntityRef(new Entity { Bits = nextSyntheticEntity++ });
        byHostId[hostId] = entity;
        byEntity[entity] = hostId;
        return entity;
    }

    public string HostIdFor(EntityRef entity) =>
        byEntity.TryGetValue(entity, out var hostId)
            ? hostId
            : entity.ToString();
}
