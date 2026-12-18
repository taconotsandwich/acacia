using System.Reflection;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Acacia.Engine.Window;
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
            "type = \"PlayerSettingsAsset\"\n"
                + "fullscreen_mode = \"borderless\"\n"
                + "frame_update_mode = \"on_demand\"\n"
                + "frame_render_mode = \"on_demand\"\n"
                + "color_space = \"gamma\"\n"
                + "default_cursor_lock_mode = \"confined\"\n"
        );

        var player = ProjectSettings.Get<PlayerSettingsAsset>();

        Assert.Equal(WindowMode.Borderless, player.FullscreenMode);
        Assert.Equal(FrameUpdateMode.OnDemand, player.FrameUpdateMode);
        Assert.Equal(FrameRenderMode.OnDemand, player.FrameRenderMode);
        Assert.Equal(ColorSpace.Gamma, player.ColorSpace);
        Assert.Equal(CursorLockMode.Confined, player.DefaultCursorLockMode);
    }

    [Fact]
    public void PhysicsSettings_LoadCombineModesByEitherNameOrValue()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://physics3d",
            "type = \"PhysicsSettings3DAsset\"\nfriction_combine = \"maximum\"\nrestitution_combine = \"Multiply\""
        );
        LoadDataAsset(
            "settings://physics2d",
            "type = \"PhysicsSettings2DAsset\"\nfriction_combine = \"minimum\"\nrestitution_combine = 2"
        );

        Assert.Equal(CombineMode.Maximum, ProjectSettings.Get<PhysicsSettings3DAsset>().FrictionCombine);
        Assert.Equal(CombineMode.Multiply, ProjectSettings.Get<PhysicsSettings3DAsset>().RestitutionCombine);
        Assert.Equal(CombineMode.Minimum, ProjectSettings.Get<PhysicsSettings2DAsset>().FrictionCombine);
        Assert.Equal(CombineMode.Maximum, ProjectSettings.Get<PhysicsSettings2DAsset>().RestitutionCombine);
    }

    [Theory]
    [InlineData("\"MAXIMUM\"")]
    [InlineData("\"max\"")]
    [InlineData("true")]
    public void PhysicsSettings_RejectUnknownCombineNames(string value)
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode($"type = \"PhysicsSettings3DAsset\"\nfriction_combine = {value}");

        TreeValueException error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics3d"), payload)
        );
        Assert.Equal("friction_combine", error.Path);
    }

    [Fact]
    public void PhysicsSettings_RejectCombineValuesOutsideTheEnumStorage()
    {
        DataBridge.ClearCache();
        var payload = TestDataPayload.Encode("type = \"PhysicsSettings3DAsset\"\nfriction_combine = 300");

        Assert.Equal(
            "friction_combine: 300 is not a declared CombineMode value.",
            Assert
                .Throws<TreeValueException>(() =>
                    DataBridge.CacheDataAsset(AssetId.FromStableName("settings://physics3d"), payload)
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
                $"{Path.GetFileName(path)} names {typeName}, which is not a managed settings type."
            );

            DataBridge.ClearCache();
            var assetId = AssetId.New();
            Assert.Equal(0, DataBridge.CacheDataAsset(assetId, payload));
            Assert.IsType(settingsType, DataBridge.GetCached(assetId));
            loaded.Add(typeName);
        }

        Assert.Contains("PlayerSettingsAsset", loaded);
        Assert.Contains("PhysicsSettings3DAsset", loaded);
        Assert.Contains("PhysicsSettings2DAsset", loaded);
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
