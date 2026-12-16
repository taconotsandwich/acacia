using System.Linq.Expressions;
using System.Reflection;
using System.Runtime.Loader;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private const string ExpressionSelectorScriptFqn = "Acacia.Weaver.TestFixtures.ExpressionSelectorScript";

    [Fact]
    public void Expression_tree_over_a_woven_field_names_its_property()
    {
        string dll = StageAggregateCompilerFixture(
            "{\"schemaVersion\":"
                + EcsManifestSchema
                + ",\"types\":[{"
                + "\"fullName\":\""
                + ExpressionSelectorScriptFqn
                + "\",\"typeId\":1,"
                + "\"fixedFields\":[{\"name\":\"Count\",\"rustType\":\"test\",\"memberPath\":[\"Count\"],"
                + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0}],"
                + "\"dynamicFields\":[],\"aggregateFields\":[]}]}"
        );
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-expression-selector-" + Guid.NewGuid().ToString("N"),
            isCollectible: true
        );
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            Type script = loadContext
                .LoadFromAssemblyPath(dll)
                .GetType(ExpressionSelectorScriptFqn, throwOnError: true)!;
            var selector = (LambdaExpression)script.GetMethod("CountSelector")!.Invoke(null, null)!;
            var member = Assert.IsAssignableFrom<MemberExpression>(selector.Body);
            var property = Assert.IsAssignableFrom<PropertyInfo>(member.Member);
            Assert.Equal("Count", property.Name);
            Assert.Equal(typeof(int), property.PropertyType);
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Expression_tree_over_a_woven_array_field_is_rejected_loudly()
    {
        string dll = StageAggregateCompilerFixture(
            "{\"schemaVersion\":"
                + EcsManifestSchema
                + ",\"types\":[{"
                + "\"fullName\":\""
                + ExpressionSelectorScriptFqn
                + "\",\"typeId\":1,\"fixedFields\":[],"
                + "\"dynamicFields\":[{\"name\":\"Points\",\"memberPath\":[\"Points\"],\"kind\":1,"
                + "\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":false,\"defaultValue\":null,"
                + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}"
        );

        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Points", error.Message);
        Assert.Contains("PointSelector", error.Message);
    }
}
