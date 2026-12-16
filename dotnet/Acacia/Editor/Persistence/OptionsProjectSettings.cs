using Acacia.Engine.CompilerServices;
using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public static class OptionsProjectSettings
{
    public static IReadOnlyList<OptionsSection> GetSections()
    {
        return PersistenceRegistry
            .GetOptionsSchemas()
            .Select(static schema => new OptionsSection(schema, IsRegistered: true))
            .ToArray();
    }

    public static T Get<T>()
        where T : class, new()
    {
        return Options.Get<T>();
    }

    public static void Save<T>()
        where T : class, new()
    {
        Options.Save<T>();
    }

    public static void Reset<T>()
        where T : class, new()
    {
        Options.Reset<T>();
    }

    public static void Reset<T>(string fieldName)
        where T : class, new()
    {
        Options.Reset<T>(fieldName);
    }
}
