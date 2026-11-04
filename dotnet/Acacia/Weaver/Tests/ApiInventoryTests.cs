using System.Text.Json;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed class ApiInventoryTests
{
    private const string FixtureNamespace = "Acacia.Weaver.TestFixtures.ApiInventory";

    private static string FixtureDll =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll");

    [Fact]
    public void Lists_public_types_with_their_nested_types_and_kinds()
    {
        var listed = ApiInventory.Read(FixtureDll)
            .Where(type => type.Namespace == FixtureNamespace)
            .Select(type => (type.Name, type.Display, type.Kind));

        Assert.Equal(
            [
                ("IListed", "IListed", "interface"),
                ("ListedAdvanced", "ListedAdvanced", "class"),
                ("ListedClass", "ListedClass", "class"),
                ("ListedClass.Nested", "ListedClass.Nested", "class"),
                ("ListedClass.Nested.Deep", "ListedClass.Nested.Deep", "class"),
                ("ListedDelegate", "ListedDelegate", "delegate"),
                ("ListedEnum", "ListedEnum", "enum"),
                ("ListedGeneric`2", "ListedGeneric<TKey, TValue>", "class"),
                ("ListedGeneric`2.Nested", "ListedGeneric<TKey, TValue>.Nested", "class"),
                (
                    "ListedGeneric`2.NestedGeneric`1",
                    "ListedGeneric<TKey, TValue>.NestedGeneric<TOther>",
                    "class"
                ),
                ("ListedStruct", "ListedStruct", "struct"),
            ],
            listed);
    }

    [Fact]
    public void Command_writes_the_list_as_json()
    {
        string directory = Directory.CreateTempSubdirectory().FullName;
        try
        {
            string output = Path.Combine(directory, "nested", "api.json");

            int exit = global::WeaverCli.Run(["--api-inventory", "--assembly", FixtureDll, "--output", output]);

            Assert.Equal(0, exit);
            using JsonDocument document = JsonDocument.Parse(File.ReadAllText(output));
            JsonElement generic = document.RootElement
                .EnumerateArray()
                .Single(type => type.GetProperty("name").GetString() == "ListedGeneric`2");
            Assert.Equal(FixtureNamespace, generic.GetProperty("namespace").GetString());
            Assert.Equal("ListedGeneric<TKey, TValue>", generic.GetProperty("display").GetString());
            Assert.Equal("class", generic.GetProperty("kind").GetString());
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void Missing_assembly_fails_the_command()
    {
        string directory = Directory.CreateTempSubdirectory().FullName;
        try
        {
            string output = Path.Combine(directory, "api.json");
            string missing = Path.Combine(directory, "missing.dll");

            Assert.Equal(1, global::WeaverCli.Run(["--api-inventory", "--assembly", missing, "--output", output]));
            Assert.False(File.Exists(output));
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Theory]
    [InlineData("--api-inventory")]
    [InlineData("--api-inventory", "--assembly", "a.dll")]
    [InlineData("--api-inventory", "--output", "api.json")]
    [InlineData("--api-inventory", "--assembly", "a.dll", "--assembly", "b.dll", "--output", "api.json")]
    [InlineData("--api-inventory", "--metadata", "--assembly", "a.dll", "--output", "api.json")]
    [InlineData("--api-inventory", "--inspect", "--assembly", "a.dll", "--output", "api.json")]
    public void Malformed_command_is_refused(params string[] args)
    {
        Assert.Equal(1, global::WeaverCli.Run(args));
    }

    // Without this refusal, forgetting the mode would weave the assembly in place.
    [Fact]
    public void Output_without_the_mode_does_not_touch_the_assembly()
    {
        string directory = Directory.CreateTempSubdirectory().FullName;
        try
        {
            string copy = Path.Combine(directory, "TestFixtures.dll");
            File.Copy(FixtureDll, copy);
            byte[] before = File.ReadAllBytes(copy);

            int exit = global::WeaverCli.Run(["--assembly", copy, "--output", Path.Combine(directory, "api.json")]);

            Assert.Equal(1, exit);
            Assert.Equal(before, File.ReadAllBytes(copy));
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }
}
