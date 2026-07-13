using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;

if (args.Length != 3)
{
    throw new ArgumentException(
        "Expected paths to the window-absent, render-only, and window-present Acacia.Engine assemblies.");
}

AssemblySurface windowAbsent = AssemblySurface.Read(args[0]);
AssemblySurface renderOnly = AssemblySurface.Read(args[1]);
AssemblySurface windowPresent = AssemblySurface.Read(args[2]);

windowAbsent.RequireTypePresent("Acacia.Engine.PlayerSettings", "window-absent");
renderOnly.RequireTypePresent("Acacia.Engine.PlayerSettings", "render-only");
windowPresent.RequireTypePresent("Acacia.Engine.PlayerSettings", "window-present");

string[] windowTypes =
[
    "Acacia.Engine.Cursor",
    "Acacia.Engine.CursorLockMode",
    "Acacia.Engine.CursorMode",
    "Acacia.Engine.FullscreenMode",
    "Acacia.Engine.Window",
    "Acacia.Engine.WindowDescriptor",
    "Acacia.Engine.WindowId",
    "Acacia.Engine.WindowMode",
    "Acacia.Engine.WindowSize",
];

string[] windowSettings =
[
    "default_width",
    "default_height",
    "fullscreen_mode",
    "resizable",
    "vsync",
    "target_frame_rate",
    "run_in_background",
    "default_cursor_visible",
    "default_cursor_lock_mode",
];

foreach (string type in windowTypes)
{
    windowAbsent.RequireTypeAbsent(type, "window-absent");
    renderOnly.RequireTypeAbsent(type, "render-only");
    windowPresent.RequireTypePresent(type, "window-present");
}

windowAbsent.RequireTypeAbsent("Acacia.Engine.ColorSpaceMode", "window-absent");
renderOnly.RequireTypePresent("Acacia.Engine.ColorSpaceMode", "render-only");
windowPresent.RequireTypePresent("Acacia.Engine.ColorSpaceMode", "window-present");

foreach (string setting in windowSettings)
{
    windowAbsent.RequireMemberAbsent("Acacia.Engine.PlayerSettings", setting, "window-absent");
    renderOnly.RequireMemberAbsent("Acacia.Engine.PlayerSettings", setting, "render-only");
    windowPresent.RequireMemberPresent("Acacia.Engine.PlayerSettings", setting, "window-present");
}

windowAbsent.RequireMemberAbsent("Acacia.Engine.PlayerSettings", "color_space", "window-absent");
renderOnly.RequireMemberPresent("Acacia.Engine.PlayerSettings", "color_space", "render-only");
windowPresent.RequireMemberPresent("Acacia.Engine.PlayerSettings", "color_space", "window-present");

internal sealed class AssemblySurface
{
    private readonly HashSet<string> _types;
    private readonly IReadOnlyDictionary<string, HashSet<string>> _members;
    private readonly HashSet<string> _publicTypes;
    private readonly IReadOnlyDictionary<string, HashSet<string>> _publicMembers;

    private AssemblySurface(
        HashSet<string> types,
        IReadOnlyDictionary<string, HashSet<string>> members,
        HashSet<string> publicTypes,
        IReadOnlyDictionary<string, HashSet<string>> publicMembers)
    {
        _types = types;
        _members = members;
        _publicTypes = publicTypes;
        _publicMembers = publicMembers;
    }

    public static AssemblySurface Read(string path)
    {
        using FileStream stream = File.OpenRead(path);
        using PEReader peReader = new(stream);
        MetadataReader reader = peReader.GetMetadataReader();
        HashSet<string> types = new(StringComparer.Ordinal);
        Dictionary<string, HashSet<string>> members = new(StringComparer.Ordinal);
        HashSet<string> publicTypes = new(StringComparer.Ordinal);
        Dictionary<string, HashSet<string>> publicMembers = new(StringComparer.Ordinal);

        foreach (TypeDefinitionHandle handle in reader.TypeDefinitions)
        {
            TypeDefinition type = reader.GetTypeDefinition(handle);
            string name = reader.GetString(type.Name);
            string typeNamespace = reader.GetString(type.Namespace);
            string fullName = string.IsNullOrEmpty(typeNamespace) ? name : $"{typeNamespace}.{name}";
            types.Add(fullName);
            if ((type.Attributes & TypeAttributes.VisibilityMask) == TypeAttributes.Public)
            {
                publicTypes.Add(fullName);
            }

            HashSet<string> typeMembers = new(StringComparer.Ordinal);
            HashSet<string> publicTypeMembers = new(StringComparer.Ordinal);
            foreach (FieldDefinitionHandle fieldHandle in type.GetFields())
            {
                FieldDefinition field = reader.GetFieldDefinition(fieldHandle);
                string fieldName = reader.GetString(field.Name);
                typeMembers.Add(fieldName);
                if ((field.Attributes & FieldAttributes.FieldAccessMask) == FieldAttributes.Public)
                {
                    publicTypeMembers.Add(fieldName);
                }
            }

            foreach (PropertyDefinitionHandle propertyHandle in type.GetProperties())
            {
                PropertyDefinition property = reader.GetPropertyDefinition(propertyHandle);
                string propertyName = reader.GetString(property.Name);
                typeMembers.Add(propertyName);
                PropertyAccessors accessors = property.GetAccessors();
                if (IsPublic(reader, accessors.Getter) || IsPublic(reader, accessors.Setter))
                {
                    publicTypeMembers.Add(propertyName);
                }
            }

            members[fullName] = typeMembers;
            publicMembers[fullName] = publicTypeMembers;
        }

        return new AssemblySurface(types, members, publicTypes, publicMembers);
    }

    private static bool IsPublic(MetadataReader reader, MethodDefinitionHandle handle) =>
        !handle.IsNil
        && (reader.GetMethodDefinition(handle).Attributes & MethodAttributes.MemberAccessMask)
            == MethodAttributes.Public;

    public void RequireTypeAbsent(string type, string surface)
    {
        if (_types.Contains(type))
        {
            throw new InvalidOperationException($"{surface} assembly unexpectedly exposes {type}.");
        }
    }

    public void RequireTypePresent(string type, string surface)
    {
        if (!_publicTypes.Contains(type))
        {
            throw new InvalidOperationException($"{surface} assembly is missing public type {type}.");
        }
    }

    public void RequireMemberAbsent(string type, string member, string surface)
    {
        if (_members.TryGetValue(type, out HashSet<string>? members) && members.Contains(member))
        {
            throw new InvalidOperationException(
                $"{surface} assembly unexpectedly exposes {type}.{member}.");
        }
    }

    public void RequireMemberPresent(string type, string member, string surface)
    {
        if (!_publicMembers.TryGetValue(type, out HashSet<string>? members)
            || !members.Contains(member))
        {
            throw new InvalidOperationException(
                $"{surface} assembly is missing public member {type}.{member}.");
        }
    }
}
