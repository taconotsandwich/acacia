using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

// Value trees the Rust #[serializable] derive writes under aval/tree/*.rust.aval
// (crates/acacia-script-rs/tests/integration/tree_interop), read here with the
// generated codecs of the same logical types.
public partial class SerializationGoldenTests
{
    [Fact]
    public void RustTree_AnOlderVersionIsUpgradedAroundACurrentOne()
    {
        byte[] fixture = SerializationFixtures.Read("aval/tree/versioned.rust.aval");

        TreeHero hero = TreeSerializer.Read<TreeHero>(fixture, TreeLoadMode.Strict);

        Assert.Equal([$"upgrade {TreeReader.DefaultVersion} level 3", "load"], hero.calls);
        Assert.Equal(["legacy_titles", "level", "rank", "stat"], hero.names);
        Assert.Equal(40, hero.level);
        Assert.Equal(["Squire", "Knight"], hero.titles);
        Assert.Equal((9, 1), (hero.stat.value, hero.stat.bonus));
    }
}
