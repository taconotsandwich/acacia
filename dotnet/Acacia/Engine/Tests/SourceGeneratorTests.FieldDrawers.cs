using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void FieldDrawer_IsDeclaredByItsAttributeDescriptorKey()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed class RangeSliderAttribute : InspectorAttribute { }
                public abstract class SharedDrawer : FieldDrawer { }

                [CustomFieldDrawer(typeof(RangeSliderAttribute))]
                public sealed class RangeSliderDrawer : SharedDrawer { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "fieldDrawer script://GameAssembly/Game.RangeSliderAttribute Game.RangeSliderDrawer Game."
                        + "RangeSliderDrawer",
                },
                declared.Entries
            )
        );
    }

    [Fact]
    public void SecondFieldDrawerForOneAttribute_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed class RangeSliderAttribute : InspectorAttribute { }

                [CustomFieldDrawer(typeof(RangeSliderAttribute))]
                public sealed class RangeSliderDrawer : FieldDrawer { }

                [CustomFieldDrawer(typeof(RangeSliderAttribute))]
                public sealed class OtherSliderDrawer : FieldDrawer { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Diagnostic error = Assert.Single(fixture.Errors, diagnostic => diagnostic.Id == "ACACIA701");
        Assert.Contains(
            "'Game.OtherSliderDrawer' and 'Game.RangeSliderDrawer' both draw 'Game.RangeSliderAttribute'",
            error.GetMessage()
        );
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void FieldDrawer_MustNameAnInspectorAttributeItDraws()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed class PlainAttribute : System.Attribute { }
                public abstract class SharedAttribute : InspectorAttribute { }
                public sealed class RangeSliderAttribute : InspectorAttribute { }

                [CustomFieldDrawer(typeof(PlainAttribute))]
                public sealed class PlainDrawer : FieldDrawer { }

                [CustomFieldDrawer(typeof(SharedAttribute))]
                public sealed class SharedDrawer : FieldDrawer { }

                public sealed class UnnamedDrawer : FieldDrawer { }

                [CustomFieldDrawer(typeof(RangeSliderAttribute))]
                public sealed class NotADrawer { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Equal(
            new[]
            {
                "'Game.NotADrawer' has [CustomFieldDrawer] but is not a FieldDrawer.",
                "Field drawer 'Game.PlainDrawer' draws 'Game.PlainAttribute', which is not an InspectorAttribute.",
                "Field drawer 'Game.SharedDrawer' draws 'Game.SharedAttribute', which is abstract and so on no field.",
                "Field drawer 'Game.UnnamedDrawer' must name the attribute it draws with [CustomFieldDrawer(typeof(...)"
                    + ")].",
            },
            fixture
                .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
                .Select(diagnostic => diagnostic.GetMessage())
                .Order(StringComparer.Ordinal)
        );
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }
}
