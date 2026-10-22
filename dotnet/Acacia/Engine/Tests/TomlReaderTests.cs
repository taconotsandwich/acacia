using Acacia.Engine.Serialization;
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
    public void Parse_RootTypeIsEnvelope_NestedTypeKeyStaysInTable()
    {
        // The root `type` is the asset-type envelope. A `type` key inside a table (e.g. an input
        // action's value type) is an ordinary nested field and must NOT shadow the root type.
        var toml = "type = \"InputActionMapAsset\"\n"
            + "[maps.Gameplay.actions.Move]\n"
            + "type = \"Vector2\"\n"
            + "[[maps.Gameplay.actions.Move.bindings]]\n"
            + "composite = \"Directions\"\n[maps.Gameplay.actions.Move.bindings.parts]\nup = \"Keyboard/KeyW\"\ndown = \"Keyboard/KeyS\"\nleft = \"Keyboard/KeyA\"\nright = \"Keyboard/KeyD\"";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("InputActionMapAsset", typeName);

        var maps = Assert.IsType<Dictionary<string, object>>(fields["maps"]);
        var gameplay = Assert.IsType<Dictionary<string, object>>(maps["Gameplay"]);
        var actions = Assert.IsType<Dictionary<string, object>>(gameplay["actions"]);
        var move = Assert.IsType<Dictionary<string, object>>(actions["Move"]);
        Assert.Equal("Vector2", move["type"]);
        var bindings = Assert.IsType<List<object>>(move["bindings"]);
        var first = Assert.IsType<Dictionary<string, object>>(bindings[0]);
        Assert.Equal("Directions", first["composite"]);
    }

    [Fact]
    public void Parse_SubtablePathWalksIntoLastArrayOfTablesEntry()
    {
        // A sub-table path through an array-of-tables targets the most recently appended element:
        // [a.b.parts] after [[a.b]] opens `parts` inside the last `b` entry. The authored
        // InputActionMapAsset uses exactly this shape for a TwoKey composite's [parts] table under
        // its [[bindings]] -- regression guard for the natively-parsed input map (api_findings #49).
        var toml = "type = \"InputActionMapAsset\"\n"
            + "[maps.Gameplay.actions.Ascend]\n"
            + "type = \"Axis\"\n"
            + "[[maps.Gameplay.actions.Ascend.bindings]]\n"
            + "composite = \"TwoKey\"\n"
            + "[maps.Gameplay.actions.Ascend.bindings.parts]\n"
            + "positive = \"Keyboard/Space\"\n"
            + "negative = \"Keyboard/ShiftLeft\"";
        var (typeName, fields) = TomlReader.Parse(toml);
        Assert.Equal("InputActionMapAsset", typeName);

        var maps = Assert.IsType<Dictionary<string, object>>(fields["maps"]);
        var gameplay = Assert.IsType<Dictionary<string, object>>(maps["Gameplay"]);
        var actions = Assert.IsType<Dictionary<string, object>>(gameplay["actions"]);
        var ascend = Assert.IsType<Dictionary<string, object>>(actions["Ascend"]);
        var bindings = Assert.IsType<List<object>>(ascend["bindings"]);
        var binding = Assert.IsType<Dictionary<string, object>>(Assert.Single(bindings));
        Assert.Equal("TwoKey", binding["composite"]);
        var parts = Assert.IsType<Dictionary<string, object>>(binding["parts"]);
        Assert.Equal("Keyboard/Space", parts["positive"]);
        Assert.Equal("Keyboard/ShiftLeft", parts["negative"]);
    }

    [Fact]
    public void Parse_MultipleArrayEntriesEachGetTheirOwnSubtable()
    {
        // Each [[bindings]] entry gets its own [bindings.parts]: the sub-table must land in the
        // entry it was authored under, not bleed across array elements.
        var toml = "type = \"T\"\n"
            + "[[bindings]]\n"
            + "id = 1\n"
            + "[bindings.parts]\n"
            + "k = \"a\"\n"
            + "[[bindings]]\n"
            + "id = 2\n"
            + "[bindings.parts]\n"
            + "k = \"b\"";
        var (_, fields) = TomlReader.Parse(toml);
        var bindings = Assert.IsType<List<object>>(fields["bindings"]);
        Assert.Equal(2, bindings.Count);
        var first = Assert.IsType<Dictionary<string, object>>(bindings[0]);
        Assert.Equal(1L, first["id"]);
        Assert.Equal("a", Assert.IsType<Dictionary<string, object>>(first["parts"])["k"]);
        var second = Assert.IsType<Dictionary<string, object>>(bindings[1]);
        Assert.Equal(2L, second["id"]);
        Assert.Equal("b", Assert.IsType<Dictionary<string, object>>(second["parts"])["k"]);
    }

    [Fact]
    public void Parse_NestedTable()
    {
        var toml = "type = \"T\"\nname = \"root\"\n[atlas]\ncolumns = 4\nrows = 8";
        var (_, fields) = TomlReader.Parse(toml);
        Assert.Equal("root", fields["name"]);
        var atlas = Assert.IsType<Dictionary<string, object>>(fields["atlas"]);
        Assert.Equal(4L, atlas["columns"]);
        Assert.Equal(8L, atlas["rows"]);
    }

    [Fact]
    public void Parse_ArrayOfTables_AccumulatesEntries()
    {
        var toml = "type = \"T\"\n[[blocks]]\nid = 1\n[[blocks]]\nid = 2\n[[blocks]]\nid = 3";
        var (_, fields) = TomlReader.Parse(toml);
        var blocks = Assert.IsType<List<object>>(fields["blocks"]);
        Assert.Equal(3, blocks.Count);
        Assert.Equal(1L, Assert.IsType<Dictionary<string, object>>(blocks[0])["id"]);
        Assert.Equal(2L, Assert.IsType<Dictionary<string, object>>(blocks[1])["id"]);
        Assert.Equal(3L, Assert.IsType<Dictionary<string, object>>(blocks[2])["id"]);
    }

    [Fact]
    public void Parse_MalformedTableHeader_Throws()
    {
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"T\"\n[unterminated\nx = 1"));
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"T\"\n[]\nx = 1"));
    }

    [Fact]
    public void ToTable_RejectsNonTable()
    {
        Assert.Throws<FormatException>(() => DataValueReader.ToTable(5L, "atlas"));
    }

    [Fact]
    public void ToTableArray_RejectsNonArray()
    {
        Assert.Throws<FormatException>(() => DataValueReader.ToTableArray(5L, "blocks"));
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
        var v = DataValueReader.ToVector3(list);
        Assert.Equal(1.0f, v.X);
        Assert.Equal(2.0f, v.Y);
        Assert.Equal(3.0f, v.Z);
    }

    [Fact]
    public void ToQuaternion_FromArray()
    {
        var list = new List<object> { 0.0, 0.0, 0.0, 1.0 };
        var q = DataValueReader.ToQuaternion(list);
        Assert.Equal(0.0f, q.X);
        Assert.Equal(0.0f, q.Y);
        Assert.Equal(0.0f, q.Z);
        Assert.Equal(1.0f, q.W);
    }
}
