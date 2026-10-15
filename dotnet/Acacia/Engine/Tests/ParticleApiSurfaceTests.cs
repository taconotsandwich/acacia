using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using Acacia.Engine.Particles3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The particle scripting API is frozen: every public type of the particle
/// namespaces and every public member is pinned in
/// <c>ApiSnapshots/Particles.api.txt</c>. A difference is an API change for
/// scripts; regenerate the file (set <c>ACACIA_UPDATE_API_SNAPSHOTS=1</c>)
/// only together with the stability notes in the acacia-vfx <c>SPEC.md</c>.
/// </summary>
public class ParticleApiSurfaceTests
{
    private static readonly string[] Namespaces =
    [
        "Acacia.Engine.Particles",
        "Acacia.Engine.Particles2D",
        "Acacia.Engine.Particles3D",
    ];

    private const BindingFlags Declared =
        BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;

    private static readonly NullabilityInfoContext Nullability = new();

    [Fact]
    public void The_Particle_Api_Matches_Its_Snapshot()
    {
        string actual = Render();
        string path = Path.Combine(LocateTestsDirectory(), "ApiSnapshots", "Particles.api.txt");
        if (Environment.GetEnvironmentVariable("ACACIA_UPDATE_API_SNAPSHOTS") == "1")
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllText(path, actual);
            return;
        }

        Assert.True(File.Exists(path), $"Missing API snapshot {path}; run with ACACIA_UPDATE_API_SNAPSHOTS=1.");
        Assert.Equal(File.ReadAllText(path).ReplaceLineEndings("\n"), actual);
    }

    private static string Render()
    {
        var output = new StringBuilder();
        IEnumerable<Type> types = typeof(ParticleSystem3D).Assembly.GetExportedTypes()
            .Where(type => Namespaces.Contains(type.Namespace))
            .OrderBy(type => type.FullName, StringComparer.Ordinal);
        foreach (Type type in types)
        {
            output.Append(TypeHeader(type)).Append('\n');
            foreach (string member in Members(type).OrderBy(member => member, StringComparer.Ordinal))
                output.Append("    ").Append(member).Append('\n');
            output.Append('\n');
        }
        return output.ToString();
    }

    private static string TypeHeader(Type type)
    {
        var header = new StringBuilder();
        foreach (string attribute in Attributes(type.CustomAttributes))
            header.Append(attribute).Append(' ');

        if (type.IsEnum)
            header.Append("enum ");
        else if (type.IsInterface)
            header.Append("interface ");
        else if (typeof(Delegate).IsAssignableFrom(type))
            header.Append("delegate ");
        else if (type.IsValueType)
            header.Append(type.IsDefined(typeof(IsReadOnlyAttribute)) ? "readonly struct " : "struct ");
        else if (type.IsAbstract && type.IsSealed)
            header.Append("static class ");
        else
            header.Append(type.IsSealed ? "sealed class " : type.IsAbstract ? "abstract class " : "class ");

        header.Append(type.FullName);
        var bases = new List<string>();
        if (type.IsEnum)
            bases.Add(Name(Enum.GetUnderlyingType(type)));
        else if (type.BaseType is Type baseType && baseType != typeof(object) && baseType != typeof(ValueType))
            bases.Add(Name(baseType));
        // Only the interfaces the type adds: what the base (System.Enum among
        // them) implements changes with the runtime, not with this API.
        bases.AddRange(type.GetInterfaces()
            .Where(i => i.IsPublic && (type.BaseType is null || !i.IsAssignableFrom(type.BaseType)))
            .Select(Name)
            .Order(StringComparer.Ordinal));
        if (bases.Count > 0)
            header.Append(" : ").Append(string.Join(", ", bases));
        return header.ToString();
    }

    private static IEnumerable<string> Members(Type type)
    {
        if (type.IsEnum)
        {
            foreach (string name in Enum.GetNames(type))
            {
                object value = Convert.ChangeType(Enum.Parse(type, name), Enum.GetUnderlyingType(type));
                yield return $"{name} = {value}";
            }
            yield break;
        }

        foreach (ConstructorInfo constructor in type.GetConstructors(Declared))
            yield return $"{Static(constructor)}ctor({Parameters(constructor)})";

        foreach (FieldInfo field in type.GetFields(Declared).Where(f => !f.Name.Contains('<')))
        {
            string modifier = field.IsLiteral
                ? "const "
                : (field.IsStatic ? "static " : "") + (field.IsInitOnly ? "readonly " : "");
            yield return $"{modifier}{Name(field.FieldType, Nullability.Create(field))} {field.Name}";
        }

        foreach (PropertyInfo property in type.GetProperties(Declared))
        {
            var accessors = new List<string>();
            if (property.GetMethod is { IsPublic: true })
                accessors.Add("get;");
            if (property.SetMethod is { IsPublic: true } setter)
            {
                bool init = setter.ReturnParameter.GetRequiredCustomModifiers().Contains(typeof(IsExternalInit));
                accessors.Add(init ? "init;" : "set;");
            }
            MethodInfo accessor = property.GetMethod ?? property.SetMethod!;
            string name = property.GetIndexParameters().Length > 0
                ? $"this[{Parameters(accessor)}]"
                : property.Name;
            string propertyType = Name(property.PropertyType, Nullability.Create(property));
            yield return $"{Static(accessor)}{propertyType} {name} {{ {string.Join(" ", accessors)} }}";
        }

        foreach (EventInfo evt in type.GetEvents(Declared))
            yield return $"event {Name(evt.EventHandlerType!)} {evt.Name}";

        foreach (MethodInfo method in type.GetMethods(Declared))
        {
            if (method.IsSpecialName && !method.Name.StartsWith("op_", StringComparison.Ordinal))
                continue;
            if (method.Name.Contains('<'))
                continue;
            string generics = method.IsGenericMethodDefinition
                ? $"<{string.Join(", ", method.GetGenericArguments().Select(Name))}>"
                : "";
            string returns = Name(method.ReturnType, Nullability.Create(method.ReturnParameter));
            yield return $"{Static(method)}{returns} {method.Name}{generics}({Parameters(method)})";
        }
    }

    private static string Static(MethodBase method) => method.IsStatic ? "static " : "";

    private static string Parameters(MethodBase method) =>
        string.Join(", ", method.GetParameters().Select(Parameter));

    private static string Parameter(ParameterInfo parameter)
    {
        Type type = parameter.ParameterType;
        string modifier = "";
        if (type.IsByRef)
        {
            modifier = parameter.IsOut ? "out " : parameter.IsIn ? "in " : "ref ";
            type = type.GetElementType()!;
        }
        string text = $"{modifier}{Name(type, Nullability.Create(parameter))} {parameter.Name}";
        if (parameter.HasDefaultValue)
            text += " = " + Literal(type, parameter.DefaultValue);
        return text;
    }

    private static string Literal(Type type, object? value) => value switch
    {
        null => type.IsValueType ? "default" : "null",
        bool flag => flag ? "true" : "false",
        string text => $"\"{text}\"",
        _ when type.IsEnum => $"{type.Name}.{Enum.GetName(type, value)}",
        IFormattable number => number.ToString(null, System.Globalization.CultureInfo.InvariantCulture),
        _ => value.ToString()!,
    };

    private static IEnumerable<string> Attributes(IEnumerable<CustomAttributeData> attributes)
    {
        foreach (CustomAttributeData attribute in attributes)
        {
            string? ns = attribute.AttributeType.Namespace;
            if (ns is null || ns.StartsWith("System", StringComparison.Ordinal))
                continue;
            string name = attribute.AttributeType.Name;
            if (name.EndsWith("Attribute", StringComparison.Ordinal))
                name = name[..^"Attribute".Length];
            IEnumerable<string> arguments = attribute.ConstructorArguments
                .Select(argument => Literal(argument.ArgumentType, argument.Value))
                .Concat(attribute.NamedArguments.Select(named =>
                    $"{named.MemberName} = {Literal(named.TypedValue.ArgumentType, named.TypedValue.Value)}"));
            yield return $"[{name}({string.Join(", ", arguments)})]";
        }
    }

    private static string Name(Type type) => Name(type, null);

    private static string Name(Type type, NullabilityInfo? nullability)
    {
        if (type.IsByRef)
            return Name(type.GetElementType()!, nullability?.ElementType) + "&";
        if (type.IsArray)
            return Name(type.GetElementType()!, nullability?.ElementType) + "[]";
        if (Nullable.GetUnderlyingType(type) is Type underlying)
            return Name(underlying) + "?";

        string name = type switch
        {
            _ when type == typeof(void) => "void",
            _ when type == typeof(bool) => "bool",
            _ when type == typeof(byte) => "byte",
            _ when type == typeof(int) => "int",
            _ when type == typeof(uint) => "uint",
            _ when type == typeof(long) => "long",
            _ when type == typeof(ulong) => "ulong",
            _ when type == typeof(float) => "float",
            _ when type == typeof(double) => "double",
            _ when type == typeof(string) => "string",
            _ when type == typeof(object) => "object",
            _ when type.IsGenericParameter => type.Name,
            _ => Qualified(type),
        };
        if (type.IsGenericType)
        {
            Type[] arguments = type.GetGenericArguments();
            NullabilityInfo[]? argumentNullability = nullability?.GenericTypeArguments;
            name = name[..name.IndexOf('`')] + "<" + string.Join(", ", arguments.Select((argument, i) =>
                Name(argument, argumentNullability is { Length: > 0 } ? argumentNullability[i] : null))) + ">";
        }
        if (!type.IsValueType && nullability?.ReadState == NullabilityState.Nullable)
            name += "?";
        return name;
    }

    /// <summary>The type's name, namespace-qualified unless it is an Acacia or System type.</summary>
    private static string Qualified(Type type)
    {
        string name = type.IsNested ? $"{Qualified(type.DeclaringType!)}.{type.Name}" : type.Name;
        if (type.IsNested || type.Namespace is null)
            return name;
        bool familiar = type.Namespace.StartsWith("Acacia.Engine", StringComparison.Ordinal)
            || type.Namespace.StartsWith("System", StringComparison.Ordinal);
        return familiar ? name : $"{type.Namespace}.{name}";
    }

    private static string LocateTestsDirectory([CallerFilePath] string sourceFile = "")
    {
        string directory = Path.GetDirectoryName(sourceFile)!;
        if (File.Exists(Path.Combine(directory, "Acacia.Engine.Tests.csproj")))
            return directory;

        throw new DirectoryNotFoundException(
            $"Could not locate Acacia.Engine.Tests.csproj beside '{sourceFile}'.");
    }
}
