using System.Reflection;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Acacia.Engine.Window;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void PlayerSettingsAsset_LoadEnumNamesAsNativeSettingsSpellThem()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://player",
            "type = \"acacia.app.playersettings\"\n"
                + "fullscreen_mode = \"borderless\"\n"
                + "frame_update_mode = \"on_demand\"\n"
                + "frame_render_mode = \"on_demand\"\n"
                + "color_space = \"gamma\"\n"
                + "default_cursor_lock_mode = \"confined\"\n"
                + "present_mode = \"mailbox\"\n"
        );

        var player = ProjectSettings.Get<PlayerSettingsAsset>();

        Assert.Equal(WindowMode.Borderless, player.FullscreenMode);
        Assert.Equal(FrameUpdateMode.OnDemand, player.FrameUpdateMode);
        Assert.Equal(FrameRenderMode.OnDemand, player.FrameRenderMode);
        Assert.Equal(ColorSpace.Gamma, player.ColorSpace);
        Assert.Equal(CursorLockMode.Confined, player.DefaultCursorLockMode);
        Assert.Equal(PresentMode.Mailbox, player.PresentMode);
    }

    [Theory]
    [InlineData("\"script\"")]
    [InlineData("\"Script\"")]
    [InlineData("1")]
    public void PhysicsSettings_LoadTheSimulationModeByEitherNameOrValue(string value)
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://physics2d",
            $"type = \"acacia.physics2d.physicssettings2d\"\nsimulation_mode = {value}"
        );

        Assert.Equal(SimulationMode2D.Script, ProjectSettings.Get<PhysicsSettings2DAsset>().SimulationMode);
    }

    [Theory]
    [InlineData("\"SCRIPT\"")]
    [InlineData("\"manual\"")]
    [InlineData("true")]
    public void PhysicsSettings_RejectUnknownSimulationModeNames(string value)
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode(
            $"type = \"acacia.physics2d.physicssettings2d\"\nsimulation_mode = {value}"
        );

        TreeValueException error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics2d"), payload)
        );
        Assert.Equal("simulation_mode", error.Path);
    }

    [Fact]
    public void PhysicsSettings_RejectSimulationModeValuesOutsideTheEnumStorage()
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode("type = \"acacia.physics2d.physicssettings2d\"\nsimulation_mode = 300");

        Assert.Equal(
            "simulation_mode: 300 is not a declared SimulationMode2D value.",
            Assert
                .Throws<TreeValueException>(() =>
                    DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics2d"), payload)
                )
                .Message
        );
    }

    [Fact]
    public void ScaffoldSettingsFiles_LoadIntoTheirManagedSettingsTypes()
    {
        string scaffold = LocateScaffoldData();
        var settingsTypes = typeof(ProjectSettings)
            .Assembly.GetTypes()
            .Where(type => type.GetCustomAttribute<ProjectSettingsAttribute>() != null)
            .ToDictionary(type => type.GetCustomAttribute<AssetCatalogTypeAttribute>()!.Key, StringComparer.Ordinal);
        var loaded = new List<string>();

        foreach (string path in Directory.GetFiles(scaffold, "*.toml").Order(StringComparer.Ordinal))
        {
            string source = File.ReadAllText(path);
            if (!source.StartsWith("type = \"", StringComparison.Ordinal))
                continue;
            byte[] payload = TestDataPayload.Encode(source);
            var (typeName, _) = BinaryValueReader.Parse(payload);
            Assert.True(
                settingsTypes.TryGetValue(typeName, out Type? settingsType),
                $"{Path.GetFileName(path)} names {typeName}, which is not a managed settings type."
            );

            DataBridge.ClearCache();
            var assetId = AssetId.New();
            Assert.Equal(0, DataBridge.CacheDataAsset(assetId, payload));
            Assert.IsType(settingsType, DataBridge.GetCached(assetId));
            loaded.Add(typeName);
        }

        Assert.Contains("acacia.app.playersettings", loaded);
        Assert.Contains("acacia.physics3d.physicssettings3d", loaded);
        Assert.Contains("acacia.physics2d.physicssettings2d", loaded);
    }

    [Theory]
    [InlineData("physics2d.toml", typeof(PhysicsSettings2DAsset))]
    [InlineData("physics3d.toml", typeof(PhysicsSettings3DAsset))]
    public void ScaffoldPhysicsSettings_AreTheDefaultsOfTheirManagedClass(string file, Type type)
    {
        DataBridge.ClearCache();
        byte[] payload = TestDataPayload.Encode(File.ReadAllText(Path.Combine(LocateScaffoldData(), file)));
        var (_, data) = BinaryValueReader.Parse(payload);
        FieldInfo[] fields = type.GetFields(BindingFlags.Instance | BindingFlags.Public);
        var assetId = AssetId.New();

        Assert.Equal(0, DataBridge.CacheDataAsset(assetId, payload));

        Assert.Equal(
            fields.Select(field => AcaciaNaming.StoredKey(field.Name)).Order(StringComparer.Ordinal),
            data.Keys.Order(StringComparer.Ordinal)
        );
        object defaults = Activator.CreateInstance(type)!;
        object? loaded = DataBridge.GetCached(assetId);
        Assert.All(fields, field => Assert.Equal(field.GetValue(defaults), field.GetValue(loaded)));
    }

    private static string LocateScaffoldData()
    {
        for (DirectoryInfo? cursor = new(AppContext.BaseDirectory); cursor != null; cursor = cursor.Parent)
        {
            string candidate = Path.Combine(cursor.FullName, "crates", "acacia-project", "src", "scaffold", "data");
            if (Directory.Exists(candidate))
                return candidate;
        }
        Assert.Fail($"No crates/acacia-project/src/scaffold/data above {AppContext.BaseDirectory}.");
        return string.Empty;
    }
}
