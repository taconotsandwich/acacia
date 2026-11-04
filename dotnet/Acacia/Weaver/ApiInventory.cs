using System.ComponentModel;
using System.Text.Json;
using Mono.Cecil;

namespace Acacia.Weaver;

/// <summary>One type an assembly offers to its callers.</summary>
/// <param name="Namespace">The enclosing namespace; empty for the global one.</param>
/// <param name="Name">The metadata name, such as <c>Outer`1.Inner</c>.</param>
/// <param name="Display">The C# spelling, such as <c>Outer&lt;T&gt;.Inner</c>.</param>
/// <param name="Kind">One of class, struct, interface, enum or delegate.</param>
public sealed record ApiType(string Namespace, string Name, string Display, string Kind);

/// <summary>
/// Lists an assembly's public types, so the API docs derive their contents from
/// the assembly callers compile against instead of keeping a list of their own.
/// </summary>
/// <remarks>
/// Only the listing lives here. What a type's page says, and which public types
/// the docs leave out as internals, belongs to the docs generator.
/// </remarks>
public static class ApiInventory
{
    private const string CompilerGeneratedAttribute =
        "System.Runtime.CompilerServices.CompilerGeneratedAttribute";
    private const string EditorBrowsableAttribute =
        "System.ComponentModel.EditorBrowsableAttribute";

    /// <summary>The assembly's public types, sorted so the output is reproducible.</summary>
    public static IReadOnlyList<ApiType> Read(string assemblyPath)
    {
        string fullPath = Path.GetFullPath(assemblyPath);
        if (!File.Exists(fullPath))
            throw new WeaverException($"API inventory assembly was not found: {fullPath}");

        using AssemblyDefinition assembly = AssemblyDefinition.ReadAssembly(fullPath);
        var types = new List<ApiType>();
        foreach (TypeDefinition type in assembly.MainModule.Types.Where(type => type.IsPublic))
        {
            Collect(type, type.Namespace, string.Empty, string.Empty, types);
        }
        return types
            .OrderBy(type => type.Namespace, StringComparer.Ordinal)
            .ThenBy(type => type.Name, StringComparer.Ordinal)
            .ToList();
    }

    /// <summary>Writes <see cref="Read"/>'s list to <paramref name="outputPath"/> as JSON.</summary>
    public static void Write(string assemblyPath, string outputPath)
    {
        string json = JsonSerializer.Serialize(
            Read(assemblyPath),
            new JsonSerializerOptions
            {
                PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
                WriteIndented = true,
            });
        string fullPath = Path.GetFullPath(outputPath);
        Directory.CreateDirectory(Path.GetDirectoryName(fullPath)!);
        File.WriteAllText(fullPath, json);
    }

    // A hidden type hides what is nested in it: callers cannot name the inner
    // type without naming the outer one.
    private static void Collect(
        TypeDefinition type,
        string typeNamespace,
        string outerName,
        string outerDisplay,
        List<ApiType> types)
    {
        if (IsHidden(type))
        {
            return;
        }

        string name = outerName + type.Name;
        string display = outerDisplay + DisplayName(type);
        types.Add(new ApiType(typeNamespace, name, display, KindOf(type)));
        foreach (TypeDefinition nested in type.NestedTypes.Where(nested => nested.IsNestedPublic))
        {
            Collect(nested, typeNamespace, name + ".", display + ".", types);
        }
    }

    private static bool IsHidden(TypeDefinition type) =>
        type.Name.StartsWith('<') ||
        type.CustomAttributes.Any(attribute => attribute.AttributeType.FullName switch
        {
            CompilerGeneratedAttribute => true,
            EditorBrowsableAttribute =>
                attribute.ConstructorArguments[0].Value is int state &&
                state == (int)EditorBrowsableState.Never,
            _ => false,
        });

    // A nested type's GenericParameters repeat its declaring type's, in front of
    // its own; the arity in its name counts only its own.
    private static string DisplayName(TypeDefinition type)
    {
        int tick = type.Name.IndexOf('`');
        if (tick < 0)
        {
            return type.Name;
        }

        int arity = int.Parse(type.Name[(tick + 1)..]);
        IEnumerable<string> parameters =
            type.GenericParameters.TakeLast(arity).Select(parameter => parameter.Name);
        return $"{type.Name[..tick]}<{string.Join(", ", parameters)}>";
    }

    private static string KindOf(TypeDefinition type)
    {
        if (type.IsInterface)
        {
            return "interface";
        }
        if (type.IsEnum)
        {
            return "enum";
        }
        if (type.IsValueType)
        {
            return "struct";
        }
        return type.BaseType?.FullName == "System.MulticastDelegate" ? "delegate" : "class";
    }
}
