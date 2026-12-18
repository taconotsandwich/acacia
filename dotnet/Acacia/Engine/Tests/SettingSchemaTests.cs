using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="SettingSchema"/> and its <see cref="SettingBlock"/> are plain
/// managed data, so the former-name rules run without a native world.
/// </summary>
public class SettingSchemaTests
{
    private static SettingField Field(string name, params string[] formerNames) =>
        new(
            name,
            SettingValueKind.F32,
            new SettingValue.F32(0.5f),
            SettingBlend.Lerp,
            name,
            "",
            null,
            [],
            null,
            null,
            formerNames
        );

    [Fact]
    public void FormerNameReachesTheFieldUnderItsCurrentName()
    {
        var block = new SettingBlock(new SettingSchema("test.Former", [Field("density", "old_density")]));

        block.Set("old_density", SettingOverride<SettingValue>.Set(new SettingValue.F32(0.75f)));

        Assert.Equal(new SettingValue.F32(0.75f), block.Get("density").Value);
        Assert.True(block.Get("old_density").Overrides);
    }

    [Fact]
    public void EncodedBlockWritesTheCurrentNameAndDecodesBack()
    {
        var schema = new SettingSchema("test.Former", [Field("density", "old_density")]);
        var block = new SettingBlock(schema);
        block.Set("old_density", SettingOverride<SettingValue>.Set(new SettingValue.F32(0.25f)));

        var decoded = SettingBlock.Decode(schema, block.Encode());

        Assert.Equal(new SettingValue.F32(0.25f), decoded.Get("density").Value);
        Assert.True(decoded.Get("density").Overrides);
    }

    [Fact]
    public void UnknownFieldReportsUnknownField()
    {
        var block = new SettingBlock(new SettingSchema("test.Former", [Field("density")]));

        var error = Assert.Throws<SettingError>(() => block.Get("missing"));

        Assert.Equal(SettingErrorCode.UnknownField, error.Code);
    }

    [Fact]
    public void FormerNameClashingWithACurrentNameIsInvalid()
    {
        var error = Assert.Throws<SettingError>(() =>
            new SettingSchema("test.Former", [Field("density", "gain"), Field("gain")])
        );

        Assert.Equal(SettingErrorCode.InvalidSchema, error.Code);
    }

    [Fact]
    public void OneFormerNameOnTwoFieldsIsInvalid()
    {
        var error = Assert.Throws<SettingError>(() =>
            new SettingSchema("test.Former", [Field("density", "old"), Field("gain", "old")])
        );

        Assert.Equal(SettingErrorCode.InvalidSchema, error.Code);
    }
}
