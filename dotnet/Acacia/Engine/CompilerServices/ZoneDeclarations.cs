using System.ComponentModel;
using Acacia.Engine.Zones;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ZoneDeclarations
{
    private const string GameplayOwner = "managed:gameplay";
    private static readonly Dictionary<string, (SettingSchema Schema, ZoneResolveMode ResolveMode)[]> Declared = new(
        StringComparer.Ordinal
    );
    private static readonly HashSet<string> Staged = new(StringComparer.Ordinal);
    private static bool _hasHostRegistrations;

    [ThreadStatic]
    private static ZoneRegistration? _pending;

    public static void Declare(string owner, IReadOnlyList<(SettingSchema Schema, ZoneResolveMode ResolveMode)> schemas)
    {
        foreach (var declared in schemas)
            ZoneException.Translate(() =>
            {
                declared.Schema.Validate();
                return 0;
            });
        Declared[owner] = schemas.ToArray();
        if (_pending != null)
            Stage(owner, Declared[owner]);
    }

    /// <summary>
    /// The untyped binding of the registered override type <paramref name="typeName"/>, which a generated
    /// override's <c>EncodeFields</c> builds its block against.
    /// </summary>
    public static ZoneType<SettingBlock> Bind(string typeName) =>
        new(ZoneOverrideRegistry.BindHandle(typeName), block => block.Clone(), block => block.Clone());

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

    private static void Stage(string owner, (SettingSchema Schema, ZoneResolveMode ResolveMode)[] schemas)
    {
        if (!Staged.Add(owner))
            throw new ZoneException(
                ZoneErrorCode.SchemaConflict,
                "An assembly declared zone schemas twice during registration."
            );
        foreach (var (schema, resolveMode) in schemas)
            using (var binding = _pending!.RegisterSchema(schema, resolveMode)) { }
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
        catch (ZoneException error) when (error.Error == ZoneErrorCode.StaleHandle) { }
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
