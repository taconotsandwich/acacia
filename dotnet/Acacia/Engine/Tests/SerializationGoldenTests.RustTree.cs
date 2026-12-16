using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

// Value trees the Rust #[serializable] derive writes under aval/tree/*.rust.aval
// (crates/acacia-script-rs/tests/integration/tree_interop), read here with the
// generated codecs of the same logical types.
public partial class SerializationGoldenTests
{
    [Fact]
    public void RustTree_ACycleReadsSharedAndWritesTheSameBytes()
    {
        var loop = new TreeChain { label = "loop" };
        loop.next = loop;
        var dash = new TreeDash { distance = 3.5f };
        var book = new TreeAbilityBook { first = loop, second = dash };
        book.all.Add(dash);
        book.all.Add(null);
        book.all.Add(loop);
        book.named["self"] = loop;
        book.named["$dash"] = dash;

        byte[] fixture = SerializationFixtures.AssertShared("aval/tree/cycle.rust.aval", TreeSerializer.Write(book));

        TreeAbilityBook copy = TreeSerializer.Read<TreeAbilityBook>(fixture, TreeLoadMode.Strict);
        TreeChain chain = Assert.IsType<TreeChain>(copy.first);
        Assert.Same(chain, chain.next);
        Assert.Same(chain, copy.all[2]);
        Assert.Same(chain, copy.named["self"]);
        Assert.Equal(3.5f, Assert.IsType<TreeDash>(copy.second).distance);
        Assert.Same(copy.second, copy.all[0]);
        Assert.Same(copy.second, copy.named["$dash"]);
        Assert.Null(copy.all[1]);
        AssertRewritesTo(fixture, copy);
    }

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
