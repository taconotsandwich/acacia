using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine.Cameras2D;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void ComponentEditor_RunsItsHooksOnTypedFields()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(CameraFollowTestEditor).Assembly.Location });
        session.Invoke(() =>
        {
            var declaration = Assert.Single(
                session.Declarations.ComponentEditors,
                editor => editor.EditorType == typeof(CameraFollowTestEditor).FullName);
            ComponentEditorReply Run(string hook, string? changed, float x, float y, float damping) =>
                session.ComponentEditors.Run(new ComponentEditorRequest(
                    hook,
                    declaration.ComponentType,
                    changed,
                    new JsonObject { ["Offset"] = new JsonArray(x, y), ["Damping"] = damping }));

            var added = Run(ComponentEditorRequest.AddedHook, null, 1, 0, 12);
            Assert.Equal(new[] { new ComponentFieldEdit("Offset", "1,2") }, added.Edits);
            Assert.Null(added.Refusal);

            var accepted = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, 4);
            Assert.Empty(accepted.Edits);
            Assert.Null(accepted.Refusal);

            var refused = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, -1);
            Assert.Empty(refused.Edits);
            Assert.Equal(new ComponentEditorRefusal("Damping must not be negative.", Fixed: false), refused.Refusal);

            var fixedUp = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, 500);
            Assert.Equal(new[] { new ComponentFieldEdit("Damping", "100") }, fixedUp.Edits);
            Assert.Equal(new ComponentEditorRefusal("Damping is capped at 100.", Fixed: true), fixedUp.Refusal);

            var changed = Run(ComponentEditorRequest.ChangedHook, "Damping", 1, 2, 0);
            Assert.Equal(new[] { new ComponentFieldEdit("Offset", "0,0") }, changed.Edits);
            Assert.Empty(Run(ComponentEditorRequest.ChangedHook, "Offset", 1, 2, 0).Edits);
        });
    }

    [Fact]
    public void InspectorTarget_NamesFieldsOnTheScriptWithoutConstructingIt()
    {
        var values = new JsonObject
        {
            ["Offset"] = new JsonArray(1.5f, -2f),
            ["Damping"] = 3,
        };
        var target = new InspectorTarget<CameraFollow2D>(values);

        Assert.Equal(new Vector2(1.5f, -2f), target.Get(s => s.Offset));
        Assert.Equal(3f, target.Get(s => s.Damping));
        Assert.Equal(new PropertyPath("Offset"), target.Path(s => s.Offset));

        target.Set(s => s.Damping, 0.25f);
        target.Set(s => s.Damping, 0.5f);
        Assert.Equal(0.5f, target.Get(s => s.Damping));
        Assert.Equal(
            new[] { new ComponentFieldEdit("Damping", "0.5") },
            target.Reply(null).Edits);

        Assert.Throws<ArgumentException>(() => target.Get(s => s.Damping * 2));
        var missing = Assert.Throws<ArgumentException>(() => target.Get(s => s.Target));
        Assert.Contains("no serialized field 'Target'", missing.Message);
        Assert.Throws<ArgumentOutOfRangeException>(() => target.Set(s => s.Damping, float.NaN));

        target.ReadOnly = true;
        Assert.Throws<InvalidOperationException>(() => target.Set(s => s.Damping, 1f));
    }

    [Fact]
    public void ComponentEditorRegistry_PrefersProjectOverPackageOverEngine()
    {
        static ComponentEditorEntry Entry(string componentType, string editorType) =>
            new(componentType, editorType, () => new CameraFollowTestEditor());

        var registry = ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (ComponentEditorLevel.Engine, "Engine", [Entry("a", "EngineA"), Entry("b", "EngineB"), Entry("c", "EngineC")]),
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB"), Entry("c", "PackageOneC")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("c", "PackageTwoC")]),
                (ComponentEditorLevel.Project, "Project", [Entry("c", "ProjectC")]),
            });
        Assert.Equal(
            new[]
            {
                new ComponentEditorDeclaration("a", "EngineA"),
                new ComponentEditorDeclaration("b", "PackageOneB"),
                new ComponentEditorDeclaration("c", "ProjectC"),
            },
            registry.Declarations);

        var error = Assert.Throws<InvalidOperationException>(() => ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (ComponentEditorLevel.Engine, "Engine", [Entry("b", "EngineB")]),
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("b", "PackageTwoB")]),
            }));
        Assert.Equal(
            "'PackageOneB' (PackageOne) and 'PackageTwoB' (PackageTwo) both edit 'b' at the package level; " +
            "one ComponentEditor<T> per component type may be declared there.",
            error.Message);
    }
}

public sealed class CameraFollowTestEditor : ComponentEditor<CameraFollow2D>
{
    protected override void OnAdded(InspectorTarget<CameraFollow2D> target) =>
        target.Set(s => s.Offset, target.Get(s => s.Offset) + new Vector2(0, 2));

    protected override ValidationResult Validate(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        var damping = target.Get(s => s.Damping);
        if (damping < 0)
        {
            return ValidationResult.Refuse("Damping must not be negative.");
        }

        return damping > 100
            ? ValidationResult.Refuse("Damping is capped at 100.", () => target.Set(s => s.Damping, 100f))
            : ValidationResult.Ok;
    }

    protected override void OnChanged(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        if (changed == target.Path(s => s.Damping) && target.Get(s => s.Damping) == 0)
        {
            target.Set(s => s.Offset, Vector2.Zero);
        }
    }
}
