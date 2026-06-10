using Xunit;

namespace Acacia.Engine.Tests;

public class TomlReaderTests
{
    [Fact]
    public void Parse_StringValue()
    {
        var toml = "type = \"TestType\"\nName = \"hello\"";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("TestType", typeName);
        Assert.Equal("hello", fields["Name"]);
    }

    [Fact]
    public void Parse_StringEscapes()
    {
        var toml = "type = \"T\"\nMsg = \"line1\\nline2\\ttab\\\\back\\\"quote\"";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal("line1\nline2\ttab\\back\"quote", fields["Msg"]);
    }

    [Fact]
    public void Parse_IntegerValue()
    {
        var toml = "type = \"T\"\nCount = 42";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(42L, fields["Count"]);
    }

    [Fact]
    public void Parse_NegativeInteger()
    {
        var toml = "type = \"T\"\nOffset = -10";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(-10L, fields["Offset"]);
    }

    [Fact]
    public void Parse_FloatValue()
    {
        var toml = "type = \"T\"\nDamage = 25.5";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(25.5, fields["Damage"]);
    }

    [Fact]
    public void Parse_ScientificNotation()
    {
        var toml = "type = \"T\"\nScale = 1.5e2";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(150.0, fields["Scale"]);
    }

    [Fact]
    public void Parse_BooleanValues()
    {
        var toml = "type = \"T\"\nEnabled = true\nVisible = false";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(true, fields["Enabled"]);
        Assert.Equal(false, fields["Visible"]);
    }

    [Fact]
    public void Parse_ArrayOfFloats()
    {
        var toml = "type = \"T\"\nPosition = [1.0, 2.5, 3.0]";
        var (_, fields) = TomlReader.Parse(toml);
        var list = Assert.IsType<List<object>>(fields["Position"]);
        Assert.Equal(3, list.Count);
        Assert.Equal(1.0, list[0]);
        Assert.Equal(2.5, list[1]);
        Assert.Equal(3.0, list[2]);
    }

    [Fact]
    public void Parse_EmptyArray()
    {
        var toml = "type = \"T\"\nItems = []";
        var (_, fields) = TomlReader.Parse(toml);
        var list = Assert.IsType<List<object>>(fields["Items"]);
        Assert.Empty(list);
    }

    [Fact]
    public void Parse_SkipsComments()
    {
        var toml = "# this is a comment\ntype = \"T\"\n# another comment\nVal = 1";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("T", typeName);
        Assert.Equal(1L, fields["Val"]);
    }

    [Fact]
    public void Parse_SkipsBlankLines()
    {
        var toml = "\ntype = \"T\"\n\nVal = 2\n\n";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal(2L, fields["Val"]);
    }

    [Fact]
    public void Parse_MissingType_Throws()
    {
        var toml = "Damage = 25.0\nRange = 50.0";
        Assert.Throws<FormatException>(() => TomlReader.Parse(toml));
    }

    [Fact]
    public void Parse_MissingEquals_Throws()
    {
        var toml = "type = \"T\"\nBadLine";
        Assert.Throws<FormatException>(() => TomlReader.Parse(toml));
    }

    [Fact]
    public void Parse_UnterminatedString_Throws()
    {
        var toml = "type = \"T\"\nName = \"unterminated";
        Assert.Throws<FormatException>(() => TomlReader.Parse(toml));
    }

    [Fact]
    public void Parse_StopsAtTableHeader()
    {
        // The flat reader models only root-level key=value pairs. A table header ends the root
        // section: the top-level type and flat fields above it are read, and the nested tables
        // below (parsed natively by the consuming asset type) are ignored rather than throwing.
        var toml = "type = \"InputActionMapAsset\"\n"
            + "[maps.Gameplay.actions.Move]\n"
            + "type = \"Vector2\"\n"
            + "[[maps.Gameplay.actions.Move.bindings]]\n"
            + "composite = \"Wasd\"";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("InputActionMapAsset", typeName);
        Assert.Empty(fields);
    }

    [Fact]
    public void Parse_MultipleFields()
    {
        var toml = "type = \"WeaponStats\"\nDamage = 25.0\nFireRate = 2.5\nRange = 50.0\nAutomatic = true";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("WeaponStats", typeName);
        Assert.Equal(25.0, fields["Damage"]);
        Assert.Equal(2.5, fields["FireRate"]);
        Assert.Equal(50.0, fields["Range"]);
        Assert.Equal(true, fields["Automatic"]);
    }

    [Fact]
    public void ToVector3_FromArray()
    {
        var list = new List<object> { 1.0, 2.0, 3.0 };
        var v = TomlReader.ToVector3(list);
        Assert.Equal(1.0f, v.X);
        Assert.Equal(2.0f, v.Y);
        Assert.Equal(3.0f, v.Z);
    }

    [Fact]
    public void ToQuaternion_FromArray()
    {
        var list = new List<object> { 0.0, 0.0, 0.0, 1.0 };
        var q = TomlReader.ToQuaternion(list);
        Assert.Equal(0.0f, q.X);
        Assert.Equal(0.0f, q.Y);
        Assert.Equal(0.0f, q.Z);
        Assert.Equal(1.0f, q.W);
    }
}
