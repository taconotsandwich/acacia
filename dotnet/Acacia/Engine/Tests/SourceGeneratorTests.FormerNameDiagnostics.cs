using System.Collections.Immutable;
using System.Globalization;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// ACASER003: an old name <c>[FormerlyNamed]</c> gives must not be one another field of the
/// type, another type, another enum member or another data asset implementation still has
/// or claims, since a stored tree could then mean either.
/// </summary>
public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(
        "[Serializable] public sealed class Hero { public int gold; [FormerlyNamed(\"gold\")] public int coins; }",
        "gold", "coins")]
    [InlineData(
        "[Serializable] public sealed class Hero { [FormerlyNamed(\"gold\")] public int coins; [FormerlyNamed(\"gold\")] public int gems; }",
        "gold", "gems")]
    [InlineData(
        "[Serializable] public class Unit { public int gold; } [Serializable] public sealed class Hero : Unit { [FormerlyNamed(\"gold\")] public int coins; }",
        "gold", "coins")]
    [InlineData(
        "[Serializable] public sealed class Item { public int value; } [Serializable, FormerlyNamed(\"Game.Item\")] public sealed class Loot { public int value; }",
        "Game.Item", "Loot")]
    [InlineData(
        "[Serializable, FormerlyNamed(\"Game.Item\")] public sealed class Loot { } [Serializable, FormerlyNamed(\"Game.Item\")] public sealed class Prize { }",
        "Game.Item", "Prize")]
    [InlineData(
        "public enum Weather { Rain, [FormerlyNamed(\"Rain\")] Storm }",
        "Rain", "Storm")]
    [InlineData(
        "public enum Weather { [FormerlyNamed(\"Hail\")] Snow, [FormerlyNamed(\"Hail\")] Sleet }",
        "Hail", "Sleet")]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable] public sealed class Heal : AbilityAction { } " +
        "[Serializable, FormerlyNamed(\"Old.Heal\")] public sealed class Mend : AbilityAction { } " +
        "public sealed class AbilityData : AcaciaData { [Reference] public List<AbilityAction> actions = new(); }",
        "Heal", "Mend")]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable, FormerlyNamed(\"Old.Bolt\")] public sealed class Spark : AbilityAction { } " +
        "[Serializable, FormerlyNamed(\"Older.Bolt\")] public sealed class Zap : AbilityAction { } " +
        "public sealed class AbilityData : AcaciaData { [Reference] public List<AbilityAction> actions = new(); }",
        "Bolt", "Zap")]
    [InlineData(
        "public partial class Mover : AcaciaScript { } [FormerlyNamed(\"Game.Mover\")] public partial class Walker : AcaciaScript { }",
        "Game.Mover", "Walker")]
    [InlineData(
        "[FormerlyNamed(\"Game.Mover\")] public partial class Runner : AcaciaScript { } [FormerlyNamed(\"Game.Mover\")] public partial class Walker : AcaciaScript { }",
        "Game.Mover", "Walker")]
    public void FormerNames_ANameAnotherDeclarationUsesIsAnError(string members, string name, string at)
    {
        RunTreeCodecGenerator(AbilitySource(string.Empty, members), out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER003", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            $"'[FormerlyNamed]' name '{name}' is already used by another field or type",
            error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal(at, LocationText(error));
    }

    [Theory]
    [InlineData("[Serializable] public sealed class Hero { [FormerlyNamed(\"gold\", \"money\")] public int coins; public int gems; }")]
    [InlineData("[Serializable, FormerlyNamed(\"Game.Item\", \"Game.Prize\")] public sealed class Loot { }")]
    [InlineData("public enum Weather { [FormerlyNamed(\"Rainy\", \"Drizzle\")] Rain, Snow }")]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable, FormerlyNamed(\"Old.Heal\")] public sealed class Heal : AbilityAction { } " +
        "public sealed class AbilityData : AcaciaData { [Reference] public List<AbilityAction> actions = new(); }")]
    [InlineData("[FormerlyNamed(\"Game.Mover\", \"Old.Mover\")] public partial class Walker : AcaciaScript { }")]
    public void FormerNames_NamesNothingElseUsesAreFine(string members)
    {
        RunTreeCodecGenerator(AbilitySource(string.Empty, members), out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
    }
}
