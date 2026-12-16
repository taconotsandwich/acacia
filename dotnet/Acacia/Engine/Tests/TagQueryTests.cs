using Xunit;

namespace Acacia.Engine.Tests;

public class TagQueryTests
{
    [Fact]
    public void QueryOwnsItsNamesAndEncodesExplicitMatching()
    {
        string[] names = { "Actor.Enemy", "Quest.Target" };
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
    public void InvalidNamesCannotBecomeQueries(string name) =>
        Assert.Throws<ArgumentException>(() => new TagQuery(new[] { name }, TagQueryMode.Any));

    [Fact]
    public void EmptyQueryRetainsAnyAllNoneSemantics()
    {
        Assert.Equal("", new TagQuery(Array.Empty<string>(), TagQueryMode.All).Encode());
        Assert.Throws<ArgumentOutOfRangeException>(() => new TagQuery(Array.Empty<string>(), (TagQueryMode)9));
    }
}
