using System.ComponentModel;
using Acacia.Engine.Zones;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ZoneDeclarations
{
    private const string GameplayOwner = "managed:gameplay";
    private static readonly Dictionary<string, ZoneSchema[]> Declared = new(StringComparer.Ordinal);
    private static readonly HashSet<string> Staged = new(StringComparer.Ordinal);
    private static bool _hasHostRegistrations;

    [ThreadStatic]
    private static ZoneRegistration? _pending;

    public static void Declare(string owner, IReadOnlyList<ZoneSchema> schemas)
    {
        foreach (var schema in schemas)
            schema.Validate();
        Declared[owner] = schemas.ToArray();
        if (_pending != null)
            Stage(owner, Declared[owner]);
    }

    internal static void Begin()
    {
        Abort();
        _pending = ZoneOverrideRegistry.BeginRegistration(GameplayOwner);
        Staged.Clear();
        try
        {
            foreach (var pair in Declared.OrderBy(pair => pair.Key, StringComparer.Ordinal))
                Stage(pair.Key, pair.Value);
        }
        catch
        {
            Abort();
            throw;
        }
    }

    private static void Stage(string owner, ZoneSchema[] schemas)
    {
        if (!Staged.Add(owner))
            throw new ZoneError(
                ZoneErrorCode.SchemaConflict,
                "An assembly declared zone schemas twice during registration."
            );
        foreach (var schema in schemas)
            using (var binding = _pending!.RegisterSchema(schema)) { }
    }

    internal static void Complete(bool committedByHost = false)
    {
        var pending = _pending;
        if (pending == null)
            return;
        _pending = null;
        if (committedByHost)
            pending.CompletedByHost();
        else
            pending.Commit();
        _hasHostRegistrations = Staged.Count > 0 || _hasHostRegistrations;
        Staged.Clear();
    }

    internal static void Abort()
    {
        var pending = _pending;
        _pending = null;
        Staged.Clear();
        if (pending == null)
            return;
        try
        {
            pending.Abort();
        }
        catch (ZoneError error) when (error.Code == ZoneErrorCode.StaleHandle) { }
    }

    internal static void ClearDeclarations()
    {
        Abort();
        Declared.Clear();
    }

    internal static void Unload()
    {
        bool unregister = _hasHostRegistrations;
        ClearDeclarations();
        if (!unregister)
            return;
        _hasHostRegistrations = false;
        ZoneOverrideRegistry.Unregister(GameplayOwner);
    }
}
