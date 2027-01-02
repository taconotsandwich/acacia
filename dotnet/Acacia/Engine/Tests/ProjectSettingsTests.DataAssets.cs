using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    private static void LoadDataAsset(string id, string toml)
    {
        var assetId = id.StartsWith("settings://", StringComparison.Ordinal)
            ? AssetId.FromStableName(id)
            : AssetId.Parse(id);
        Assert.Equal(0, DataBridge.CacheDataAsset(assetId, TestDataPayload.Encode(toml)));
    }
}
