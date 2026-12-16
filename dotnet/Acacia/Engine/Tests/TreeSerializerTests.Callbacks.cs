using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The generated codecs call <see cref="ISerializationCallbacks.OnBeforeSave"/> before a value
/// is written and <see cref="ISerializationCallbacks.OnAfterLoad"/> after its fields are filled.
/// </summary>
public partial class TreeSerializerTests
{
    [Fact]
    public void Callbacks_OnBeforeSaveRunsBeforeTheFieldsAreWritten()
    {
        var inventory = new TreeInventory();
        inventory.items.AddRange(new[] { "rope", "lamp" });

        Dictionary<string, object> table = TreeSerializer.WriteTable(inventory);

        Assert.Equal("rope,lamp", table["packed"]);
        Assert.Equal(new Dictionary<string, object> { ["count"] = 1L }, table["tally"]);
        Assert.Equal(new[] { "save" }, inventory.calls);
    }

    [Fact]
    public void Callbacks_OnAfterLoadRunsAfterTheFieldsAreFilled()
    {
        var table = new Dictionary<string, object>
        {
            ["packed"] = "map,key",
            ["tally"] = new Dictionary<string, object> { ["count"] = 4L },
        };

        TreeInventory inventory = Read<TreeInventory>(table, TreeLoadMode.Strict);

        Assert.Equal(new[] { "load map,key 4" }, inventory.calls);
        Assert.Equal(new[] { "map", "key" }, inventory.items);
        Assert.True(inventory.tally.loaded);
    }

    [Fact]
    public void Callbacks_AStructRootSeesItsOwnCallbacks()
    {
        TreeTally tally = TreeSerializer.Read<TreeTally>(TreeSerializer.Write(new TreeTally()), TreeLoadMode.Strict);

        Assert.Equal((1, true), (tally.count, tally.loaded));
    }

    [Fact]
    public void Callbacks_TheDefaultMethodsDoNothing()
    {
        TreeQuiet quiet = TreeSerializer.Read<TreeQuiet>(
            TreeSerializer.Write(new TreeQuiet { value = 5 }),
            TreeLoadMode.Strict
        );

        Assert.Equal(5, quiet.value);
    }
}
