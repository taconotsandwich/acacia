using System.Text.Json;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Theory]
    [InlineData("acacia.render2d.SpriteRenderer")]
    [InlineData("SpriteRenderer")]
    [InlineData("123456789")]
    [InlineData("Sprite Renderer")]
    [InlineData("script:Game.Actor")]
    public void SectionEnable_PreservesTheSectionKey(string key)
    {
        var transport = new RecordingTransport();
        const string api = "Acacia.Editor.Inspection.Inspector.SetSectionEnabled";
        transport.ResponsesByApi[api] = HostSuccessNull();
        using (EditorApi.InstallNativeHost(transport))
        {
            Inspector.SetSectionEnabled(default, key, false);
            Inspector.SetSectionEnabled(default, key, true);
        }

        Assert.Equal(2, transport.RequestJsons.Count);
        for (var index = 0; index < 2; index++)
        {
            using var document = JsonDocument.Parse(transport.RequestJsons[index]);
            Assert.Equal(api, document.RootElement.GetProperty("api").GetString());
            var arguments = document.RootElement.GetProperty("arguments");
            Assert.Equal(key, arguments.GetProperty("section").GetString());
            Assert.Equal(index == 1, arguments.GetProperty("enabled").GetBoolean());
            Assert.True(arguments.TryGetProperty("node", out _));
        }
    }
}
