using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NodeRoleTests
{
    /// <summary>The codes <c>acacia_node_get_role</c> writes for each native <c>RoleScope</c>.</summary>
    [Theory]
    [InlineData((byte)0, RoleScope.Any)]
    [InlineData((byte)1, RoleScope.Client)]
    [InlineData((byte)2, RoleScope.Server)]
    public void A_Native_Code_Reads_As_Its_Role(byte code, RoleScope role)
    {
        Assert.Equal(code, (byte)role);
        Assert.Equal(role, Node.RoleFromCode(code));
    }

    [Fact]
    public void Every_Role_Has_A_Native_Code()
    {
        Assert.Equal(new[] { RoleScope.Any, RoleScope.Client, RoleScope.Server }, Enum.GetValues<RoleScope>());
        Assert.Throws<ArgumentOutOfRangeException>(() => Node.RoleFromCode(3));
    }

    [Fact]
    public void A_Node_That_Names_No_Role_Is_In_Any()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "node.role",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_node_create_with_dimension",
                "acacia_node_get_role"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Node node = Node.FromEntity(NativeMethods.acacia_node_create_with_dimension(0));
            Assert.Equal(RoleScope.Any, node.Role);

            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_node_destroy(node.Inner));
            Assert.Throws<InvalidEntityException>(() => node.Role);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
