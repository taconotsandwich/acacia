using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public static class OptionsProjectSettings
{
    public static IReadOnlyList<OptionsSection> GetSections()
    {
        return PersistenceRegistry
            .GetOptionsSchemas()
            .Select(static schema => new OptionsSection(PersistedType.From(schema), IsRegistered: true))
            .ToArray();
    }

    public static T Get<T>()
        where T : class, new()
    {
        return Options.Get<T>();
    }

    public static AcaciaAwaitable Save<T>()
        where T : class, new()
    {
        return Options.Save<T>();
    }

    public static AcaciaAwaitable Reset<T>()
        where T : class, new()
    {
        return Options.Reset<T>();
    }

    public static AcaciaAwaitable Reset<T>(string fieldName)
        where T : class, new()
    {
        return Options.Reset<T>(fieldName);
    }
}
