using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData("public class W<T> : EditorWindow { public int Value; }", "ACACIA702", "generic")]
    [InlineData(
        "public class Outer { private class W : EditorWindow { public int Value; } }",
        "ACACIA702",
        "accessible"
    )]
    [InlineData("public class W : EditorWindow { public object Value; }", "ACASER001", "'object'")]
    [InlineData("public class W : EditorWindow { public int[,] Value; }", "ACASER001", "array")]
    [InlineData(
        "public class W : EditorWindow { [SerializeField] private readonly int value; }",
        "ACACIA702",
        "readonly"
    )]
    [InlineData("public class W : EditorWindow { public System.Action Value; }", "ACASER001", "System.Action")]
    [InlineData("public class W : EditorWindow { public W(int n) { } public int Value; }", "ACACIA702", "constructor")]
    [InlineData(
        "[System.Serializable] public sealed class P { public object Value; } public class W : EditorWindow { public P "
            + "Value; }",
        "ACASER001",
        "'object'"
    )]
    [InlineData(
        "public class W : EditorWindow { public System.Collections.Generic.List<object> Values; }",
        "ACASER001",
        "'object'"
    )]
    [InlineData("public class W : EditorWindow { public System.DateTime Value; }", "ACASER001", "'System.DateTime'")]
    [InlineData(
        "public class W : EditorWindow { public System.Collections.Generic.List<int[]> Values; }",
        "ACASER001",
        "directly inside an array or list"
    )]
    [InlineData(
        "public class W : EditorWindow { public System.Collections.Generic.HashSet<System.Guid> Values; }",
        "ACASER001",
        "a set holds strings"
    )]
    [InlineData(
        "public class Other : EditorWindow { } public class W : EditorWindow { public Other Value; }",
        "ACASER001",
        "not stored by value"
    )]
    [InlineData("public class W : EditorWindow { [SerializeField] private static int value; }", "ACACIA702", "static")]
    [InlineData(
        "public class W : EditorWindow { [field: SerializeField] public int Value { get; set; } }",
        "ACACIA702",
        "backing"
    )]
    public void UnsupportedWindowState_IsAGeneratorDiagnostic(string declaration, string id, string reason)
    {
        var fixture = RunEditorGenerator("using Acacia.Editor.Windows; using Acacia.Engine; " + declaration);
        Assert.Contains(fixture.Errors, error =>
            error.Id == id && error.GetMessage().Contains(reason, StringComparison.OrdinalIgnoreCase)
        );
    }

    /// <summary>
    /// A window gets a tree codec over the fields between it and <c>EditorWindow</c>: its
    /// public and private <c>[SerializeField]</c> fields and those of a window base in the
    /// same assembly, keyed by field name. The host creates windows, so the codec only
    /// reads into an existing one.
    /// </summary>
    [Fact]
    public void WindowState_RoundTripsThroughTheTreeCodec()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using System;
            using Acacia.Editor.Windows;
            using Acacia.Engine;
            using Acacia.Engine.CompilerServices;

            namespace Studio
            {
                public abstract class ToolWindow : EditorWindow
                {
                    public float Zoom = 1f;
                    [SerializeField] private string dock = "left";
                    public string Dock { get => dock; set => dock = value; }
                }

                public sealed class LaterWindow : ToolWindow
                {
                    public int Count;
                    [SerializeField] private string note = "default";
                    [NonSerialized] public int Transient;
                    public string Note { get => note; set => note = value; }
                }

                public static class Pins
                {
                    public static byte[] Save()
                    {
                        var window = new LaterWindow
                        {
                            Count = 7, Zoom = 2.5f, Transient = 9, Dock = "bottom", Note = "kept",
                        };
                        return TreeSerializer.Write(window);
                    }

                    public static string Load(byte[] bytes)
                    {
                        var window = new LaterWindow();
                        TreeSerializer.ReadInto(ref window, bytes, TreeLoadMode.Strict);
                        string create;
                        try
                        {
                            TreeSerializer.Read<LaterWindow>(bytes, TreeLoadMode.Strict);
                            create = "created";
                        }
                        catch (InvalidOperationException)
                        {
                            create = "no-create";
                        }
                        var zoom = window.Zoom.ToString(System.Globalization.CultureInfo.InvariantCulture);
                        return $"{window.Count}|{zoom}|{window.Dock}|{window.Note}|{window.Transient}|{create}";
                    }
                }
            }
            """
        );

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Type pins = declared.Fixture.GetType("Studio.Pins", throwOnError: true)!;
            byte[] bytes = (byte[])pins.GetMethod("Save")!.Invoke(null, null)!;
            Assert.Equal(
                new[] { "Count", "Zoom", "dock", "note" },
                BinaryValueReader.DecodeTable(bytes).Keys.ToArray()
            );
            Assert.Equal(
                "7|2.5|bottom|kept|0|no-create",
                (string)pins.GetMethod("Load")!.Invoke(null, new object[] { bytes })!
            );
        });
    }
}
