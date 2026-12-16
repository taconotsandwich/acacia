using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Engine.Tests.Abilities;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A data asset's <c>[Reference]</c> object names its implementation with the TOML
/// <c>type</c> key, by short or canonical name, and the asset holds a tree: no object is shared.
/// </summary>
public partial class DataAssetTests
{
    /// <summary>
    /// The plan's example, which the acacia-import suite bakes into <c>aval/ability_data.rust.aval</c>.
    /// </summary>
    private const string AbilityExample = """
        type = "AbilityData"
        ability_name = "Toxic Detonation"
        cooldown = { min = 1.0, max = 2.5 }
        [[actions]]
        type = "ApplyDamageAction"
        damage_type = "Poison"
        raw_damage = { input_type = "EffectStacks", multiplier = 3.0 }
        [[actions]]
        type = "CompareStatusAction"
        op = "GreaterThan"
        [actions.action_to_execute]
        type = "ApplyHealAction"
        [[on_hit]]
        type = "Burn"
        dps = 4.0
        """;

    [Fact]
    public void Load_AReferenceNamesItsImplementationWithType() => AssertAbilityExample(LoadAbility(AbilityExample));

    /// <summary>
    /// End to end: the importer bakes the example, and the data-asset load path builds its
    /// objects from those bytes, which are the bytes the C# tests encode the TOML to.
    /// </summary>
    [Fact]
    public void Load_TheImportedAbilityExampleBuildsItsReferences()
    {
        byte[] imported = SerializationFixtures.AssertShared(
            "aval/ability_data.rust.aval",
            TestDataPayload.Encode(AbilityExample)
        );
        DataBridge.ClearCache();
        var id = AssetId.New();

        Assert.Equal(0, DataBridge.CacheDataAsset(id, imported));

        AssertAbilityExample(Assert.IsType<AbilityData>(DataBridge.GetCached(id)));
    }

    private static void AssertAbilityExample(AbilityData ability)
    {
        Assert.Equal("Toxic Detonation", ability.abilityName);
        Assert.Equal((1f, 2.5f), (ability.cooldown.min, ability.cooldown.max));
        Assert.Equal(2, ability.actions.Count);
        var damage = Assert.IsType<ApplyDamageAction>(ability.actions[0]);
        Assert.Equal(
            (DamageType.Poison, InputType.EffectStacks, 3f),
            (damage.damageType, damage.rawDamage.inputType, damage.rawDamage.multiplier)
        );
        var compare = Assert.IsType<CompareStatusAction>(ability.actions[1]);
        Assert.Equal(ComparisonOperator.GreaterThan, compare.op);
        Assert.Equal(5f, Assert.IsType<ApplyHealAction>(compare.actionToExecute).amount);
        Assert.Equal(4f, Assert.IsType<Burn<Fire>>(Assert.Single(ability.onHit)).dps);
    }

    [Fact]
    public void Load_AReferenceTypeAcceptsTheCanonicalName()
    {
        AbilityData ability = LoadAbility(
            "type = \"AbilityData\"\n[[actions]]\ntype = \"Acacia.Engine.Tests.Abilities.ApplyHealAction\"\namount = 2."
                + "0\n"
        );

        Assert.Equal(2f, Assert.IsType<ApplyHealAction>(Assert.Single(ability.actions)).amount);
    }

    [Theory]
    [InlineData("HealAction")]
    [InlineData("Acacia.Engine.Tests.Abilities.HealAction")]
    public void Load_AReferenceTypeAcceptsAFormerNameOfTheImplementation(string type)
    {
        AbilityData ability = LoadAbility(
            "type = \"AbilityData\"\n[[actions]]\ntype = \"CompareStatusAction\"\n"
                + $"[actions.action_to_execute]\ntype = \"{type}\"\namount = 3.0\n"
        );

        var compare = Assert.IsType<CompareStatusAction>(Assert.Single(ability.actions));
        Assert.Equal(3f, Assert.IsType<ApplyHealAction>(compare.actionToExecute).amount);
    }

    [Fact]
    public void Load_AGenericImplementationTakesItsTypeArgumentsFromTheField()
    {
        AbilityData ability = LoadAbility(
            "type = \"AbilityData\"\n[[on_hit]]\ntype = \"Acacia.Engine.Tests.Abilities.Burn<Acacia.Engine.Tests."
                + "Abilities.Fire>\"\ndps = 2.0\n"
        );

        Assert.Equal(2f, Assert.IsType<Burn<Fire>>(Assert.Single(ability.onHit)).dps);
    }

    [Fact]
    public void Write_AGenericImplementationIsNamedByItsClosedName()
    {
        var ability = new AbilityData();
        ability.onHit.Add(new Burn<Fire> { dps = 1f });

        Dictionary<string, object> table = TreeSerializer.WriteTable(ability);

        var burn = Assert.IsType<Dictionary<string, object>>(
            Assert.Single(Assert.IsType<List<object>>(table["on_hit"]))
        );
        Assert.Equal("Acacia.Engine.Tests.Abilities.Burn<Acacia.Engine.Tests.Abilities.Fire>", burn["$type"]);
    }

    [Theory]
    [InlineData(
        "[[actions]]\ntype = \"ApplyHealAction\"\n[[actions]]\ntype = \"CompareStatusAction\"\n[actions."
            + "action_to_execute]\ntype = \"Teleport\"\n",
        "actions[1].action_to_execute.type",
        "'Teleport' is not a known [Reference] implementation of 'Acacia.Engine.Tests.Abilities.AbilityAction'."
    )]
    [InlineData("[[actions]]\namount = 2.0\n", "actions[0]", "A [Reference] object needs a 'type' key.")]
    [InlineData("[[actions]]\ntype = 3\n", "actions[0].type", "Expected a string, found an integer.")]
    [InlineData("[[actions]]\ntype = \"ApplyHealAction\"\nbogus = 1\n", "actions[0].bogus", "unknown key.")]
    [InlineData(
        "[[actions]]\ntype = \"ApplyHealAction\"\n\"$type\" = \"Acacia.Engine.Tests.Abilities.ApplyHealAction\"\n",
        "actions[0].$type",
        "unknown key."
    )]
    [InlineData(
        "[[actions]]\ntype = \"ApplyHealAction\"\n\"$id\" = 1\n",
        "actions[0]",
        "'$id' shares an object, but a data asset holds a tree: make the object its own asset and refer to it with "
            + "AssetRef<T>."
    )]
    [InlineData(
        "[[actions]]\n\"$ref\" = 1\n",
        "actions[0]",
        "'$ref' shares an object, but a data asset holds a tree: make the object its own asset and refer to it with "
            + "AssetRef<T>."
    )]
    public void Load_ABadReferenceNamesItsPath(string body, string path, string detail)
    {
        DataBridge.ClearCache();

        var error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode("type = \"AbilityData\"\n" + body))
        );

        Assert.Equal((path, detail), (error.Path, error.Detail));
    }

    private static AbilityData LoadAbility(string toml)
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
        return Assert.IsType<AbilityData>(DataBridge.GetCached(id));
    }
}
