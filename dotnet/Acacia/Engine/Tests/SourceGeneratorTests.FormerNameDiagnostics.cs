using System.Collections.Immutable;
using System.Globalization;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// ACASER003: an old name <c>[FormerlyNamed]</c> gives must not be one another field of the
/// type, another type (in the compilation or an assembly it references), another enum member
/// or another data asset implementation still has or claims, since a stored tree could then
/// mean either.
/// </summary>
public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(
        "[Serializable] public sealed class Hero { public int gold; [FormerlyNamed(\"gold\")] public int coins; }",
        "gold",
        "coins",
        "field"
    )]
    [InlineData(
        "[Serializable] public sealed class Hero { [FormerlyNamed(\"gold\")] public int coins; [FormerlyNamed(\"gold\")"
            + "] public int gems; }",
        "gold",
        "gems",
        "field"
    )]
    [InlineData(
        "[Serializable] public class Unit { public int gold; } [Serializable] public sealed class Hero : Unit { "
            + "[FormerlyNamed(\"gold\")] public int coins; }",
        "gold",
        "coins",
        "field"
    )]
    [InlineData(
        "[Serializable] public sealed class Item { public int value; } [Serializable, FormerlyNamed(\"Game.Item\")] "
            + "public sealed class Loot { public int value; }",
        "Game.Item",
        "Loot",
        "type"
    )]
    [InlineData(
        "[Serializable, FormerlyNamed(\"Game.Item\")] public sealed class Loot { } [Serializable, FormerlyNamed(\"Game."
            + "Item\")] public sealed class Prize { }",
        "Game.Item",
        "Prize",
        "type"
    )]
    [InlineData("public enum Weather { Rain, [FormerlyNamed(\"Rain\")] Storm }", "Rain", "Storm", "enum member")]
    [InlineData(
        "public enum Weather { [FormerlyNamed(\"Hail\")] Snow, [FormerlyNamed(\"Hail\")] Sleet }",
        "Hail",
        "Sleet",
        "enum member"
    )]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable] public sealed class Heal : "
            + "AbilityAction { } "
            + "[Serializable, FormerlyNamed(\"Old.Heal\")] public sealed class Mend : AbilityAction { } "
            + "public sealed class AbilityData : AcaciaDataAsset { [Reference] public List<AbilityAction> actions = "
            + "new(); }",
        "Heal",
        "Mend",
        "type"
    )]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable, FormerlyNamed(\"Old.Bolt\")] public "
            + "sealed class Spark : AbilityAction { } "
            + "[Serializable, FormerlyNamed(\"Older.Bolt\")] public sealed class Zap : AbilityAction { } "
            + "public sealed class AbilityData : AcaciaDataAsset { [Reference] public List<AbilityAction> actions = "
            + "new(); }",
        "Bolt",
        "Zap",
        "type"
    )]
    [InlineData(
        "public partial class Mover : AcaciaScript { } [FormerlyNamed(\"Game.Mover\")] public partial class Walker : "
            + "AcaciaScript { }",
        "Game.Mover",
        "Walker",
        "type"
    )]
    [InlineData(
        "[FormerlyNamed(\"Game.Mover\")] public partial class Runner : AcaciaScript { } [FormerlyNamed(\"Game.Mover\")"
            + "] public partial class Walker : AcaciaScript { }",
        "Game.Mover",
        "Walker",
        "type"
    )]
    public void FormerNames_ANameAnotherDeclarationUsesIsAnError(string members, string name, string at, string kind)
    {
        RunTreeCodecGenerator(AbilitySource(string.Empty, members), out _, out ImmutableArray<Diagnostic> diagnostics);

        AssertFormerNameInUse(diagnostics, name, at, kind);
    }

    [Theory]
    [InlineData(
        "[Serializable, FormerlyNamed(\"Lib.Bolt\")] public sealed class Spark : Lib.IAbility { } "
            + "[Serializable] public sealed class Book { [Reference] public List<Lib.IAbility> all = new(); }",
        "Lib.Bolt",
        "Spark"
    )]
    [InlineData(
        "[Serializable, FormerlyNamed(\"Lib.Box\")] public sealed class Crate<T> { public T? Item; } "
            + "[Serializable] public sealed class Shelf { public Crate<int> crate = new(); public Lib.Box<int> box = "
            + "new(); }",
        "Lib.Box",
        "Crate"
    )]
    public void FormerNames_TheFullNameOfAReferencedTypeIsAnError(string members, string name, string at)
    {
        const string library = """
            using System;
            using Acacia.Engine;

            namespace Lib
            {
                public interface IAbility { }

                [Serializable] public sealed class Bolt : IAbility { public int Power; }

                [Serializable] public sealed class Box<T> { public T? Item; }
            }
            """;

        RunGeneratorWithLibrary(
            new TreeCodecGenerator(),
            library,
            AbilitySource(string.Empty, members),
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertFormerNameInUse(diagnostics, name, at, "type");
    }

    [Theory]
    [InlineData(
        "[Serializable] public sealed class Hero { [FormerlyNamed(\"gold\", \"money\")] public int coins; public int "
            + "gems; }"
    )]
    [InlineData("[Serializable, FormerlyNamed(\"Game.Item\", \"Game.Prize\")] public sealed class Loot { }")]
    [InlineData("public enum Weather { [FormerlyNamed(\"Rainy\", \"Drizzle\")] Rain, Snow }")]
    [InlineData(
        "[Serializable] public abstract class AbilityAction { } [Serializable, FormerlyNamed(\"Old.Heal\")] public "
            + "sealed class Heal : AbilityAction { } "
            + "public sealed class AbilityData : AcaciaDataAsset { "
            + "[Reference] public List<AbilityAction> actions = new(); }"
    )]
    [InlineData("[FormerlyNamed(\"Game.Mover\", \"Old.Mover\")] public partial class Walker : AcaciaScript { }")]
    public void FormerNames_NamesNothingElseUsesAreFine(string members)
    {
        RunTreeCodecGenerator(
            AbilitySource(string.Empty, members),
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
    }

    private static void AssertFormerNameInUse(
        ImmutableArray<Diagnostic> diagnostics,
        string name,
        string at,
        string kind
    )
    {
        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER003", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            $"'[FormerlyNamed]' name '{name}' is already used by another {kind}",
            error.GetMessage(CultureInfo.InvariantCulture)
        );
        Assert.Equal(at, LocationText(error));
    }
}
