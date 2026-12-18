using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Tests;

[Serializable]
internal sealed class GoldenSave
{
    public string level = string.Empty;
    public GoldenStats stats = new();
    public Dictionary<string, bool> flags = new();
    public HashSet<string> built = new();
    public AssetRef<TextureAsset> portrait;
    public Quaternion facing;

    [Reference]
    public List<IGoldenQuest?> quests = new();

    internal static GoldenSave Sample()
    {
        var dragon = new GoldenQuest { name = "dragon", stage = 2 };
        var save = new GoldenSave
        {
            level = "forest",
            stats = new GoldenStats { health = 80, xp = 42.25 },
            portrait = AssetRef<TextureAsset>.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff"),
        };
        save.flags["met_king"] = true;
        save.flags["saw_ending"] = false;
        save.built.Add("mill");
        save.built.Add("forge");
        save.quests.Add(dragon);
        save.quests.Add(dragon);
        return save;
    }
}
