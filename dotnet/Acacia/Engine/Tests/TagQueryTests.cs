using Xunit;

namespace Acacia.Engine.Tests;

public class TagQueryTests
{
    [Fact]
    public void QueryOwnsItsTagsAndEncodesExplicitMatching()
    {
        TagId[] names = { "Actor.Enemy", "Quest.Target" };
        var query = new TagQuery(names, TagQueryMode.All, TagMatch.Descendants);
        names[0] = "Changed";
        Assert.Equal("Actor.Enemy\nQuest.Target", query.Encode());
        Assert.Equal(TagMatch.Descendants, query.Matching);
        Assert.Equal(TagQueryMode.All, query.Mode);
    }

    [Theory]
    [InlineData("")]
    [InlineData("Actor..Enemy")]
    [InlineData("Actor Enemy")]
    [InlineData("Enemy\nAlly")]
    public void InvalidNamesCannotBecomeTags(string name) => Assert.Throws<ArgumentException>(() => new TagId(name));

    [Fact]
    public void EmptyQueryRetainsAnyAllNoneSemantics()
    {
        Assert.Equal("", new TagQuery(Array.Empty<TagId>(), TagQueryMode.All).Encode());
        Assert.Throws<ArgumentOutOfRangeException>(() => new TagQuery(Array.Empty<TagId>(), (TagQueryMode)9));
    }

    [Fact]
    public void TheDefaultTagNamesNoTagAndIsRefusedInAQuery()
    {
        Assert.Equal("", default(TagId).Name);
        Assert.Throws<ArgumentException>(() => new TagQuery([default], TagQueryMode.Any));
        Assert.Equal(new TagId("Enemy"), TagId.From("Enemy"));
        Assert.NotEqual(new TagId("Enemy"), new TagId("Enemy.Boss"));
    }
}
