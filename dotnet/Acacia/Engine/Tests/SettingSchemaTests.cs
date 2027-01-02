using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="SettingSchema"/> and its <see cref="SettingBlock"/> are plain
/// managed data, so the former-name rules run without a native world.
/// </summary>
public class SettingSchemaTests
{
    private static SettingField Field(string name, params string[] formerNames) =>
        new(name, new SettingValue.Float(0.5f))
        {
            Blend = SettingBlend.Lerp,
            Label = name,
            FormerNames = formerNames,
        };

    [Fact]
    public void FormerNameReachesTheFieldUnderItsCurrentName()
    {
        var block = new SettingBlock(new SettingSchema("test.Former", [Field("density", "old_density")]));

        block.Set("old_density", SettingOverride<SettingValue>.Set(new SettingValue.Float(0.75f)));

        Assert.Equal(new SettingValue.Float(0.75f), block.Get("density").Value);
        Assert.True(block.Get("old_density").Overrides);
    }

    [Fact]
    public void EncodedBlockWritesTheCurrentNameAndDecodesBack()
    {
        var schema = new SettingSchema("test.Former", [Field("density", "old_density")]);
        var block = new SettingBlock(schema);
        block.Set("old_density", SettingOverride<SettingValue>.Set(new SettingValue.Float(0.25f)));

        var decoded = SettingBlock.Decode(schema, block.Encode());

        Assert.Equal(new SettingValue.Float(0.25f), decoded.Get("density").Value);
        Assert.True(decoded.Get("density").Overrides);
    }

    [Fact]
    public void UnknownFieldReportsUnknownField()
    {
        var block = new SettingBlock(new SettingSchema("test.Former", [Field("density")]));

        var error = Assert.Throws<SettingException>(() => block.Get("missing"));

        Assert.Equal(SettingErrorCode.UnknownField, error.Error);
    }

    [Fact]
    public void FormerNameClashingWithACurrentNameIsInvalid()
    {
        var error = Assert.Throws<SettingException>(() =>
            new SettingSchema("test.Former", [Field("density", "gain"), Field("gain")])
        );

        Assert.Equal(SettingErrorCode.InvalidSchema, error.Error);
    }

    [Fact]
    public void OneFormerNameOnTwoFieldsIsInvalid()
    {
        var error = Assert.Throws<SettingException>(() =>
            new SettingSchema("test.Former", [Field("density", "old"), Field("gain", "old")])
        );

        Assert.Equal(SettingErrorCode.InvalidSchema, error.Error);
    }
}
