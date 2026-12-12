using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void EveryBuiltInScriptDeclaresAnEditorIcon()
    {
        Type[] scripts = typeof(AcaciaScript).Assembly.GetTypes()
            .Where(type => !type.IsAbstract && type.IsSubclassOf(typeof(AcaciaScript)))
            .ToArray();
        Assert.NotEmpty(scripts);
        foreach (Type script in scripts)
        {
            IconAttribute icon = Assert.IsType<IconAttribute>(
                script.GetCustomAttribute<IconAttribute>(inherit: false));
            Assert.NotNull(EditorIcons.Name(icon.Icon));
        }
    }
}
