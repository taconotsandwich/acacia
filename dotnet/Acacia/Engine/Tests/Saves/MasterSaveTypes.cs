using System.Numerics;
using Acacia.Engine.Tests.Abilities;

namespace Acacia.Engine.Tests.Saves;

// The plan's MasterSave example at version 2. Version 1 stored `gold` where `coins` is now,
// kept the story flags it had set in a `legacyFlags` list, called the weapon slot `Hand` and
// SlayQuest `HuntQuest`.

public enum EquipmentSlotType
{
    Head,
    Body,
    [FormerlyNamed("Hand")] Weapon,
}

public sealed class EquipmentData : AcaciaDataAsset
{
    public int armor;
}

[Serializable]
public abstract class QuestState
{
    public int stage;
    [Reference] public QuestState? unlocks;
}

[Serializable, FormerlyNamed("Acacia.Engine.Tests.Saves.HuntQuest")]
public sealed class SlayQuest : QuestState
{
    public string target = "";
}

[Serializable]
public sealed class DeliverQuest : QuestState
{
    public string item = "";
}

[Serializable, Version(2)]
public sealed class MasterSave : IUpgradable, ISerializationCallbacks
{
    public Dictionary<string, bool> storyFlags = new();
    public HashSet<string> builtHouses = new();
    public Dictionary<EquipmentSlotType, AssetRef<EquipmentData>> equipped = new();
    public Dictionary<string, Range<int>> spawnWindows = new();
    public Vector3 playerPosition;
    [Reference] public List<QuestState> quests = new();   // shared references and cycles kept
    [FormerlyNamed("gold")] public int coins;
    [NonSerialized] public List<string> hooks = new();

    void IUpgradable.Upgrade(int from, StoredFields stored)
    {
        hooks.Add($"upgrade from {from}");
        if (from < 2 && stored.TryGet<List<string>>("legacyFlags", out var flags))
            foreach (var f in flags) storyFlags[f] = true;
    }

    void ISerializationCallbacks.OnAfterLoad() => hooks.Add("after load");
}
