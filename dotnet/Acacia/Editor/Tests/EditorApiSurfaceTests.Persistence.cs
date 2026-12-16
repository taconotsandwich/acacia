using Acacia.Editor.Persistence;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void PersistenceEditorSurface_UsesGeneratedSchemas()
    {
        IReadOnlyList<OptionsSection> sections = OptionsProjectSettings.GetSections();
        IReadOnlyList<PersistenceTypeSchema> saveTypes = SaveBrowser.GetSaveTypes();

        Assert.NotNull(sections);
        Assert.NotNull(saveTypes);
    }
}
