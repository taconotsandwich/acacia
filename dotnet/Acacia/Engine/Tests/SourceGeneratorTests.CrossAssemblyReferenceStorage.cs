using System.Collections.Immutable;
using System.Text;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A reference implementation from another assembly is not woven by its own assembly, so the
/// consumer generates a storage class with its public stored fields, creates that from the
/// factory, and registers the copies between the two: a sync of the fields either side changed
/// since the last copy, and a load of every stored field.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void CrossAssemblyReference_StoresForeignImplementationsInGeneratedStorage()
    {
        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            HeroWithAbility,
            new[] { CompileLibraryImage("AbilityLibrary", AbilityLibrary) },
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string storage = GeneratedSource(result, "ForeignReferenceStorage.g.cs");
        string registration = GeneratedSource(result, "ReferenceFactoryRegistration.g.cs");
        string heavy = StorageName("Library.Heavy");
        string silent = StorageName("Library.Silent");
        Assert.Contains(
            $"internal sealed class {heavy}\n    {{\n        public int Damage;\n        public float Weight;\n    }}",
            storage.ReplaceLineEndings("\n"),
            StringComparison.Ordinal
        );
        Assert.Contains(
            $"internal sealed class {silent}\n    {{\n    }}",
            storage.ReplaceLineEndings("\n"),
            StringComparison.Ordinal
        );
        Assert.DoesNotContain("Parry", storage, StringComparison.Ordinal);
        Assert.Contains(
            $"\"Library.Heavy\", static () => new global::Acacia.Generated.ForeignReferences.{heavy}());",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "ScriptReferenceRuntime.RegisterForeignReference<global::Library.Heavy, global::Acacia.Generated."
                + $"ForeignReferences.{heavy}>(",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "static (foreign, storage, synced) => { "
                + "if (ScriptReferenceRuntime.ForeignBitsChanged(foreign.Damage, synced.Damage)) "
                + "{ synced.Damage = foreign.Damage; storage.Damage = foreign.Damage; } "
                + "else { var stored = storage.Damage; "
                + "if (ScriptReferenceRuntime.ForeignBitsChanged(stored, synced.Damage)) "
                + "{ synced.Damage = stored; foreign.Damage = stored; } } "
                + "if (ScriptReferenceRuntime.ForeignBitsChanged(foreign.Weight, synced.Weight)) "
                + "{ synced.Weight = foreign.Weight; storage.Weight = foreign.Weight; } "
                + "else { var stored = storage.Weight; "
                + "if (ScriptReferenceRuntime.ForeignBitsChanged(stored, synced.Weight)) "
                + "{ synced.Weight = stored; foreign.Weight = stored; } } },",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "static (storage, foreign, synced) => { "
                + "foreign.Damage = storage.Damage; synced.Damage = foreign.Damage; "
                + "foreign.Weight = storage.Weight; synced.Weight = foreign.Weight; });",
            registration,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void CrossAssemblyReference_SyncsUnmanagedFieldsByBitsAndOtherFieldsByEquality()
    {
        const string library = """
            using System;
            using Acacia.Engine;

            namespace Library
            {
                public interface IAbility { }

                public enum Element { Fire, Ice }

                [Serializable]
                public sealed class Named : IAbility { public string Title; public Element Kind; public Node Target; }
            }
            """;

        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            HeroWithAbility,
            new[] { CompileLibraryImage("AbilityLibrary", library) },
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string registration = GeneratedSource(result, "ReferenceFactoryRegistration.g.cs");
        Assert.Contains(
            "if (ScriptReferenceRuntime.ForeignValueChanged(foreign.Title, synced.Title)) "
                + "{ synced.Title = foreign.Title; storage.Title = foreign.Title; } "
                + "else { var stored = storage.Title; "
                + "if (ScriptReferenceRuntime.ForeignValueChanged(stored, synced.Title)) "
                + "{ synced.Title = stored; foreign.Title = stored; } }",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "ScriptReferenceRuntime.ForeignBitsChanged(foreign.Kind, synced.Kind)",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "ScriptReferenceRuntime.ForeignBitsChanged(stored, synced.Kind)",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "ScriptReferenceRuntime.ForeignValueChanged(foreign.Target, synced.Target)",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "ScriptReferenceRuntime.ForeignValueChanged(stored, synced.Target)",
            registration,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void CrossAssemblyReference_RejectsForeignImplementationsWithFieldsStorageCannotHold()
    {
        const string library = """
            using System;
            using System.Collections.Generic;

            namespace Library
            {
                public interface IAbility { }

                [Serializable]
                public sealed class Bag : IAbility { public List<int> Items; }

                [Serializable]
                public sealed class Named : IAbility { public string Title; public int Rank; }
            }
            """;

        RunBehaviourGeneratorWithImages(
            HeroWithAbility,
            new[] { CompileLibraryImage("AbilityLibrary", library) },
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Diagnostic error = Assert.Single(diagnostics, diagnostic => diagnostic.Id == "ACACIA013");
        Assert.Equal(DiagnosticSeverity.Error, error.Severity);
        Assert.Contains("Library.Bag", error.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("'Items'", error.GetMessage(), StringComparison.Ordinal);
    }

    private static string StorageName(string canonicalName) =>
        $"Reference_{XxHash64.Hash(Encoding.UTF8.GetBytes(canonicalName)):X16}";

    private static string GeneratedSource(GeneratorRunResult result, string hintName) =>
        Assert.Single(result.GeneratedSources, generated => generated.HintName == hintName).SourceText.ToString();
}
