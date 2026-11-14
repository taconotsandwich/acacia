using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Engine settings files carry keys that only native code reads; the managed settings
/// types load beside them, and load every key they declare.
/// </summary>
public partial class ProjectSettingsTests
{
    [Fact]
    public void CollisionSettings_LoadTheirPresets()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://collision",
            "type = \"CollisionSettings\"\n[presets.Player]\nmembership = 2\nmask = 5\n");

        CollisionPreset player = ProjectSettings.Get<CollisionSettings>().presets["Player"];

        Assert.Equal((2u, 5u), (player.membership, player.mask));
    }

    [Theory]
    [InlineData("PlayerSettings", "decorations = true\n")]
    [InlineData("InputSettings", "[input.schemes.Pad]\nrequires = [\"Gamepad\"]\n")]
    [InlineData("InputActionMapAsset", "[maps.Gameplay.actions.Jump]\ntype = \"Button\"\n")]
    [InlineData("AudioMixerSettings", "spatializer = \"Hrtf\"\n")]
    public void EngineSettings_LoadBesideKeysOnlyNativeCodeReads(string type, string body)
    {
        DataBridge.ClearCache();

        Assert.Equal(0, DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode($"type = \"{type}\"\n{body}")));
    }
}
