using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void DrawGizmo_ListsDrawersByTypeThenMethod()
    {
        // Declared out of order, one drawer private (bound by reflection) and
        // one in a nested type drawing for a nested script type.
        const string source = """
            using System.Collections.Generic;
            using Acacia.Editor.Viewports;

            namespace Studio
            {
                public sealed class Turret { }

                public static class Outer
                {
                    public sealed class Spawner { }
                }

                public static class Log
                {
                    public static readonly List<string> Calls = new List<string>();
                }

                public static class Zeta
                {
                    [DrawGizmo(GizmoType.Selected)]
                    public static void Range(GizmoTarget<Turret> target, GizmoType type) =>
                        Log.Calls.Add("Zeta.Range " + type);

                    [DrawGizmo(GizmoType.Selected | GizmoType.NotSelected)]
                    private static void Aim(GizmoTarget<Turret> target, GizmoType type) =>
                        Log.Calls.Add("Zeta.Aim " + type);
                }

                public static class Alpha
                {
                    public static class Nested
                    {
                        [DrawGizmo(GizmoType.NotSelected)]
                        internal static void Spawn(GizmoTarget<Outer.Spawner> target, GizmoType type) =>
                            Log.Calls.Add("Alpha.Nested.Spawn " + type);
                    }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "gizmo Studio.Outer.Spawner Studio.Alpha+Nested Spawn 2",
                    "gizmo Studio.Turret Studio.Zeta Aim 3",
                    "gizmo Studio.Turret Studio.Zeta Range 1",
                },
                declared.Entries
            );

            foreach (Action run in declared.Runs)
                run();
            Assert.Equal(
                new[] { "Alpha.Nested.Spawn NotSelected", "Zeta.Aim Selected, NotSelected", "Zeta.Range Selected" },
                Assert.IsType<List<string>>(declared.StaticField("Studio.Log", "Calls"))
            );
        });
    }

    [Fact]
    public void WrongDrawGizmoSignature_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Viewports;

            public sealed class Turret { }

            public sealed class Drawers
            {
                [DrawGizmo(GizmoType.Selected)]
                public void Instance(GizmoTarget<Turret> target, GizmoType type) { }

                [DrawGizmo(GizmoType.Selected)]
                public static void NoType(GizmoTarget<Turret> target) { }

                [DrawGizmo(GizmoType.Selected)]
                public static void Generic<T>(GizmoTarget<T> target, GizmoType type) where T : class { }

                [DrawGizmo((GizmoType)0)]
                public static void Never(GizmoTarget<Turret> target, GizmoType type) { }

                private sealed class Hidden { }

                [DrawGizmo(GizmoType.Selected)]
                private static void ForHidden(GizmoTarget<Hidden> target, GizmoType type) { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.All(fixture.Errors, diagnostic => Assert.Equal("ACACIA701", diagnostic.Id));
        string[] messages = fixture.Errors.Select(diagnostic => diagnostic.GetMessage()).ToArray();
        Assert.Equal(5, messages.Length);
        AssertMessage(
            messages,
            "'Drawers.Instance(",
            "must be static, return void and take (GizmoTarget<T> target, GizmoType type)"
        );
        AssertMessage(
            messages,
            "'Drawers.NoType(",
            "must be static, return void and take (GizmoTarget<T> target, GizmoType type)"
        );
        AssertMessage(messages, "'Drawers.Generic<T>(", "must not be generic");
        AssertMessage(messages, "'Drawers.Never(", "must name GizmoType.Selected, GizmoType.NotSelected or both");
        AssertMessage(messages, "'Drawers.ForHidden(", "must be visible to their assembly");
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void DrawGizmo_WithDescriptorKey_ListsNonGenericDrawers()
    {
        const string source = """
            using System.Collections.Generic;
            using Acacia.Editor.Viewports;

            namespace Studio
            {
                public static class Log
                {
                    public static readonly List<string> Calls = new List<string>();
                }

                public static class DescriptorDrawers
                {
                    [DrawGizmo("acacia.render3d.Camera3D", GizmoType.Selected)]
                    public static void DrawCamera(GizmoTarget target, GizmoType type) =>
                        Log.Calls.Add("DrawCamera " + type);

                    [DrawGizmo("script://Rust/game::RustTurret", GizmoType.Selected | GizmoType.NotSelected)]
                    private static void DrawRustTurret(GizmoTarget target, GizmoType type) =>
                        Log.Calls.Add("DrawRustTurret " + type);
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "gizmo acacia.render3d.Camera3D Studio.DescriptorDrawers DrawCamera 1",
                    "gizmo script://Rust/game::RustTurret Studio.DescriptorDrawers DrawRustTurret 3",
                },
                declared.Entries
            );

            foreach (Action run in declared.Runs)
                run();
            Assert.Equal(
                new[] { "DrawCamera Selected", "DrawRustTurret Selected, NotSelected" },
                Assert.IsType<List<string>>(declared.StaticField("Studio.Log", "Calls"))
            );
        });
    }

    [Fact]
    public void WrongDescriptorKeyDrawGizmoSignature_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Viewports;

            public sealed class Turret { }

            public sealed class BadDescriptorDrawers
            {
                [DrawGizmo("acacia.render3d.Camera3D", GizmoType.Selected)]
                public static void WrongTarget(GizmoTarget<Turret> target, GizmoType type) { }

                [DrawGizmo("  ", GizmoType.Selected)]
                public static void BlankKey(GizmoTarget target, GizmoType type) { }

                [DrawGizmo("acacia.render3d.Camera3D", (GizmoType)0)]
                public static void Never(GizmoTarget target, GizmoType type) { }

                [DrawGizmo("acacia.render3d.Camera3D", GizmoType.Selected)]
                public static void Generic<T>(GizmoTarget target, GizmoType type) { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.All(fixture.Errors, diagnostic => Assert.Equal("ACACIA701", diagnostic.Id));
        string[] messages = fixture.Errors.Select(diagnostic => diagnostic.GetMessage()).ToArray();
        Assert.Equal(4, messages.Length);
        AssertMessage(
            messages,
            "'BadDescriptorDrawers.WrongTarget(",
            "must be static, return void and take (GizmoTarget target, GizmoType type)"
        );
        AssertMessage(messages, "'BadDescriptorDrawers.BlankKey(", "non-empty component descriptor key");
        AssertMessage(
            messages,
            "'BadDescriptorDrawers.Never(",
            "must name GizmoType.Selected, GizmoType.NotSelected or both"
        );
        AssertMessage(messages, "'BadDescriptorDrawers.Generic<T>(", "must not be generic");
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    private static void AssertMessage(string[] messages, string method, string error) =>
        Assert.Contains(messages, message =>
            message.StartsWith("[DrawGizmo]", StringComparison.Ordinal)
            && message.Contains(method, StringComparison.Ordinal)
            && message.Contains(error, StringComparison.Ordinal)
        );
}
