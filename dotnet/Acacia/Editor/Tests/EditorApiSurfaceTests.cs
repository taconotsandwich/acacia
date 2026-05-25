using System.Reflection;
using Acacia.Editor;
using Acacia.Editor.Inspection;
using Acacia.Editor.Persistence;
using Acacia.Editor.Scene;
using Acacia.Editor.Undo;
using Acacia.Engine;
using Acacia.Engine.Persistence;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorApiSurfaceTests
{
    [Fact]
    public void EditorAssembly_IsSeparateFromEngineRuntimeAssembly()
    {
        var engineReferences = typeof(Component).Assembly.GetReferencedAssemblies();

        Assert.DoesNotContain(engineReferences, reference => reference.Name == "Acacia.Editor");
    }

    [Fact]
    public void EditorStubs_ReportMissingBridge()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
        Assert.Throws<EditorBridgeUnavailableException>(() => SceneHierarchy.GetRootNodes());
    }

    [Fact]
    public void Inspector_UsesAttachComponentNaming()
    {
        var methods = typeof(Inspector).GetMethods(BindingFlags.Public | BindingFlags.Static);

        Assert.Contains(methods, method => method.Name == "AttachComponent");
        Assert.DoesNotContain(methods, method => method.Name == "AddComponent");
    }

    [Fact]
    public void UndoOperations_UseAttachComponentNotAddComponent()
    {
        var names = Enum.GetNames<EditorOperationKind>();

        Assert.Contains(nameof(EditorOperationKind.AttachComponent), names);
        Assert.DoesNotContain("AddComponent", names);
    }

    [Fact]
    public void PropertyValue_DoesNotExposeRawObjectPayload()
    {
        var publicProperties = typeof(PropertyValue).GetProperties(BindingFlags.Public | BindingFlags.Instance);

        Assert.DoesNotContain(publicProperties, property => property.PropertyType == typeof(object));
    }

    [Fact]
    public void PersistenceEditorSurface_UsesGeneratedSchemas()
    {
        IReadOnlyList<OptionsSection> sections = OptionsProjectSettings.GetSections();
        IReadOnlyList<PersistenceTypeSchema> saveTypes = SaveBrowser.GetSaveTypes();

        Assert.NotNull(sections);
        Assert.NotNull(saveTypes);
    }
}
