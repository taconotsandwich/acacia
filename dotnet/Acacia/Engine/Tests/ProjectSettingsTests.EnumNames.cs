using System.Reflection;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void PlayerSettings_LoadEnumNamesAsNativeSettingsSpellThem()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://player",
            "type = \"PlayerSettings\"\n" +
            "fullscreen_mode = \"borderless\"\n" +
            "frame_update_mode = \"on_demand\"\n" +
            "frame_render_mode = \"on_demand\"\n" +
            "color_space = \"gamma\"\n" +
            "default_cursor_lock_mode = \"confined\"\n");

        var player = ProjectSettings.Get<PlayerSettings>();

        Assert.Equal(FullscreenMode.Borderless, player.fullscreen_mode);
        Assert.Equal(FrameUpdateMode.OnDemand, player.frame_update_mode);
        Assert.Equal(FrameRenderMode.OnDemand, player.frame_render_mode);
        Assert.Equal(ColorSpaceMode.Gamma, player.color_space);
        Assert.Equal(CursorLockMode.Confined, player.default_cursor_lock_mode);
    }

    [Fact]
    public void PhysicsSettings_LoadCombineModesByEitherNameOrValue()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://physics",
            "type = \"PhysicsSettings3D\"\nfriction_combine = \"maximum\"\nrestitution_combine = \"Multiply\"");
        LoadDataAsset(
            "settings://physics2d",
            "type = \"PhysicsSettings2D\"\nfriction_combine = \"minimum\"\nrestitution_combine = 2");

        Assert.Equal(CombineMode3D.Maximum, ProjectSettings.Get<PhysicsSettings3D>().friction_combine);
        Assert.Equal(CombineMode3D.Multiply, ProjectSettings.Get<PhysicsSettings3D>().restitution_combine);
        Assert.Equal(CombineMode2D.Minimum, ProjectSettings.Get<PhysicsSettings2D>().friction_combine);
        Assert.Equal(CombineMode2D.Maximum, ProjectSettings.Get<PhysicsSettings2D>().restitution_combine);
    }

    [Theory]
    [InlineData("\"MAXIMUM\"")]
    [InlineData("\"max\"")]
    [InlineData("true")]
    public void PhysicsSettings_RejectUnknownCombineNames(string value)
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode(
            $"type = \"PhysicsSettings3D\"\nfriction_combine = {value}");

        TreeValueException error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics"), payload));
        Assert.Equal("friction_combine", error.Path);
    }

    [Fact]
    public void PhysicsSettings_RejectCombineValuesOutsideTheEnumStorage()
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode(
            "type = \"PhysicsSettings3D\"\nfriction_combine = 300");

        Assert.Equal(
            "friction_combine: 300 is not a declared CombineMode3D value.",
            Assert.Throws<TreeValueException>(() =>
                DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics"), payload)).Message);
    }

    [Fact]
    public void ScaffoldSettingsFiles_LoadIntoTheirManagedSettingsTypes()
    {
        string scaffold = LocateScaffoldData();
        var settingsTypes = typeof(ProjectSettings).Assembly.GetTypes()
            .Where(type => type.GetCustomAttribute<ProjectSettingsAttribute>() != null)
            .ToDictionary(type => type.Name, StringComparer.Ordinal);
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
                $"{Path.GetFileName(path)} names {typeName}, which is not a managed settings type.");

            DataBridge.ClearCache();
            var assetId = AssetId.New();
            Assert.Equal(0, DataBridge.CacheDataAsset(assetId, payload));
            Assert.IsType(settingsType, DataBridge.GetCached(assetId));
            loaded.Add(typeName);
        }

        Assert.Contains("PlayerSettings", loaded);
        Assert.Contains("PhysicsSettings3D", loaded);
        Assert.Contains("PhysicsSettings2D", loaded);
    }

    private static string LocateScaffoldData()
    {
        for (DirectoryInfo? cursor = new(AppContext.BaseDirectory); cursor != null; cursor = cursor.Parent)
        {
            string candidate = Path.Combine(
                cursor.FullName, "crates", "acacia-project", "src", "scaffold", "data");
            if (Directory.Exists(candidate))
                return candidate;
        }
        Assert.Fail($"No crates/acacia-project/src/scaffold/data above {AppContext.BaseDirectory}.");
        return string.Empty;
    }
}
