using Acacia.Engine.CompilerServices;
using Acacia.Engine.Physics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Engine settings files carry keys that only native code reads; the managed settings
/// types load beside them, and load every key they declare.
/// </summary>
public partial class ProjectSettingsTests
{
    [Fact]
    public void CollisionSettingsAsset_LoadTheirPresets()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://collision",
            "type = \"acacia.app.collisionsettings\"\n[presets.Player]\nmembership = 2\nmask = 5\n"
        );

        CollisionPreset player = ProjectSettings.Get<CollisionSettingsAsset>().Presets["Player"];

        Assert.Equal((2u, 5u), (player.Membership, player.Mask));
    }

    [Theory]
    [InlineData("acacia.app.playersettings", "decorations = true\n")]
    [InlineData("acacia.input.inputsettings", "[input.schemes.Pad]\nrequires = [\"Gamepad\"]\n")]
    [InlineData("acacia.input.inputactionmap", "[maps.Gameplay.actions.Jump]\ntype = \"Button\"\n")]
    [InlineData("acacia.audio.audiomixersettings", "spatializer = \"Hrtf\"\n")]
    public void EngineSettings_LoadBesideKeysOnlyNativeCodeReads(string type, string body)
    {
        DataBridge.ClearCache();

        Assert.Equal(0, DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode($"type = \"{type}\"\n{body}")));
    }
}
