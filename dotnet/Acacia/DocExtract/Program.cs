using System.Reflection;
using System.Globalization;
using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Xml.Linq;

var dllPath = "";
var xmlPath = "";
var outputPath = "";

for (int i = 0; i < args.Length - 1; i++)
{
    switch (args[i])
    {
        case "--dll": dllPath = args[++i]; break;
        case "--xml": xmlPath = args[++i]; break;
        case "--output": outputPath = args[++i]; break;
    }
}

if (string.IsNullOrEmpty(dllPath) || string.IsNullOrEmpty(xmlPath) || string.IsNullOrEmpty(outputPath))
{
    Console.Error.WriteLine("Usage: docextract --dll <path> --xml <path> --output <path>");
    return 1;
}

if (!File.Exists(dllPath)) { Console.Error.WriteLine($"DLL not found: {dllPath}"); return 1; }
if (!File.Exists(xmlPath)) { Console.Error.WriteLine($"XML not found: {xmlPath}"); return 1; }

var xmlDocs = ParseXmlDocs(xmlPath);
var assembly = Assembly.LoadFrom(Path.GetFullPath(dllPath));

var excludedTypes = new HashSet<string>
{
    "NativeMethods", "LayoutAssertions", "LayoutHashes", "FfiTypes",
    "ScriptRegistration", "ScriptFactory", "DataRegistration", "StatusCode"
};

var namespaces = new Dictionary<string, NamespaceInfo>();

foreach (var type in assembly.GetExportedTypes())
{
    if (type.Namespace is null) continue;
    if (!type.Namespace.StartsWith("Acacia.Engine")) continue;
    if (excludedTypes.Contains(type.Name)) continue;
    if (type.Name.StartsWith("Ffi") && type.Name != "FfiRenderMode") continue;
    if (type.GetCustomAttributes().Any(a => a.GetType().Name == "CompilerGeneratedAttribute")) continue;
    if (IsEditorHidden(type)) continue;

    if (!namespaces.TryGetValue(type.Namespace, out var ns))
    {
        ns = new NamespaceInfo { Types = [] };
        namespaces[type.Namespace] = ns;
    }

    ns.Types.Add(ExtractType(type, xmlDocs));
}

foreach (var ns in namespaces.Values)
    ns.Types.Sort((a, b) => string.Compare(a.Name, b.Name, StringComparison.Ordinal));

var result = new ApiMetadata { Namespaces = namespaces };
var json = JsonSerializer.Serialize(result, JsonContext.Default.ApiMetadata);

var outputDir = Path.GetDirectoryName(outputPath);
if (!string.IsNullOrEmpty(outputDir)) Directory.CreateDirectory(outputDir);
File.WriteAllText(outputPath, json);

Console.WriteLine($"Wrote {outputPath}");
var totalTypes = namespaces.Values.Sum(n => n.Types.Count);
Console.WriteLine($"  {namespaces.Count} namespaces, {totalTypes} types");
return 0;

// --- Extraction ---

TypeInfo ExtractType(Type type, Dictionary<string, DocEntry> docs)
{
    var docKey = DocKey(type);
    docs.TryGetValue(docKey, out var typeDoc);

    var kind = type.IsEnum ? "enum"
        : type.IsValueType ? "struct"
        : type.IsInterface ? "interface"
        : "class";

    var modifiers = new List<string>();
    if (type.IsAbstract && type.IsSealed) modifiers.Add("static");
    else
    {
        if (type.IsAbstract && !type.IsInterface) modifiers.Add("abstract");
        if (type.IsSealed && !type.IsValueType) modifiers.Add("sealed");
    }

    var baseType = type.BaseType is { } bt && bt != typeof(object) && bt != typeof(ValueType) && bt != typeof(Enum)
        ? FormatTypeName(bt) : null;

    var interfaces = type.GetInterfaces()
        .Where(i => i.IsPublic && !i.Namespace?.StartsWith("System") == true)
        .Select(i => FormatTypeName(i))
        .ToList();

    var info = new TypeInfo
    {
        Name = FormatTypeName(type, qualified: false),
        FullName = type.FullName ?? type.Name,
        Kind = kind,
        Modifiers = modifiers,
        BaseType = baseType,
        Interfaces = interfaces,
        Summary = typeDoc?.Summary ?? "",
        Remarks = typeDoc?.Remarks ?? "",
        Properties = [],
        Methods = [],
        Fields = [],
        Events = [],
        EnumValues = []
    };

    if (type.IsEnum)
    {
        foreach (var field in type.GetFields(BindingFlags.Public | BindingFlags.Static))
        {
            var fKey = DocKeyField(type, field);
            docs.TryGetValue(fKey, out var fDoc);
            info.EnumValues.Add(new EnumValueInfo
            {
                Name = field.Name,
                Value = Convert.ToInt64(field.GetRawConstantValue()),
                Summary = fDoc?.Summary ?? ""
            });
        }
        return info;
    }

    var flags = BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;

    foreach (var prop in type.GetProperties(flags))
    {
        if (IsCompilerGenerated(prop)) continue;
        if (IsEditorHidden(prop)) continue;
        var pKey = DocKeyProp(type, prop);
        docs.TryGetValue(pKey, out var pDoc);
        info.Properties.Add(new PropertyInfo2
        {
            Name = prop.Name,
            Type = FormatTypeName(prop.PropertyType),
            HasGet = prop.GetMethod?.IsPublic == true,
            HasSet = prop.SetMethod?.IsPublic == true,
            Summary = pDoc?.Summary ?? "",
            IsStatic = prop.GetMethod?.IsStatic == true || prop.SetMethod?.IsStatic == true
        });
    }

    foreach (var method in type.GetMethods(flags))
    {
        if (method.IsSpecialName) continue;
        if (IsCompilerGenerated(method)) continue;
        if (IsEditorHidden(method)) continue;

        var mKey = DocKeyMethod(type, method);
        docs.TryGetValue(mKey, out var mDoc);

        var parameters = method.GetParameters().Select(p =>
        {
            var paramDoc = mDoc?.Params.GetValueOrDefault(p.Name ?? "") ?? "";
            return new ParameterInfo2
            {
                Name = p.Name ?? "",
                Type = FormatParameterType(p),
                Doc = paramDoc,
                IsOptional = p.IsOptional,
                DefaultValue = p.HasDefaultValue ? FormatDefault(p.DefaultValue, p.ParameterType) : null
            };
        }).ToList();

        info.Methods.Add(new MethodInfo2
        {
            Name = FormatMethodName(method),
            ReturnType = method.ReturnType == typeof(void) ? "void" : FormatTypeName(method.ReturnType),
            IsStatic = method.IsStatic,
            Parameters = parameters,
            Summary = mDoc?.Summary ?? "",
            Returns = mDoc?.Returns ?? "",
            DeclaredIn = FormatTypeName(type, qualified: false)
        });
    }

    foreach (var field in type.GetFields(flags))
    {
        if (IsCompilerGenerated(field)) continue;
        if (IsEditorHidden(field)) continue;
        var fKey = DocKeyField(type, field);
        docs.TryGetValue(fKey, out var fDoc);
        info.Fields.Add(new FieldInfo2
        {
            Name = field.Name,
            Type = FormatTypeName(field.FieldType),
            Summary = fDoc?.Summary ?? "",
            IsStatic = field.IsStatic,
            IsReadOnly = field.IsInitOnly
        });
    }

    foreach (var evt in type.GetEvents(flags))
    {
        if (IsEditorHidden(evt)) continue;
        var eKey = $"E:{type.FullName}.{evt.Name}";
        docs.TryGetValue(eKey, out var eDoc);
        info.Events.Add(new EventInfo2
        {
            Name = evt.Name ?? "",
            Type = evt.EventHandlerType is { } ht ? FormatTypeName(ht) : "",
            Summary = eDoc?.Summary ?? ""
        });
    }

    return info;
}

// --- XML doc parsing ---

Dictionary<string, DocEntry> ParseXmlDocs(string path)
{
    var result = new Dictionary<string, DocEntry>();
    var doc = XDocument.Load(path);
    var members = doc.Descendants("member");

    foreach (var member in members)
    {
        var name = member.Attribute("name")?.Value;
        if (name is null) continue;

        var entry = new DocEntry
        {
            Summary = GetElementText(member, "summary"),
            Remarks = GetElementText(member, "remarks"),
            Returns = GetElementText(member, "returns"),
            Params = []
        };

        foreach (var param in member.Elements("param"))
        {
            var paramName = param.Attribute("name")?.Value;
            if (paramName is not null)
                entry.Params[paramName] = CleanXmlText(param);
        }

        result[name] = entry;
    }

    return result;
}

string GetElementText(XElement parent, string tag)
{
    var el = parent.Element(tag);
    return el is not null ? CleanXmlText(el) : "";
}

string CleanXmlText(XElement el)
{
    using var reader = el.CreateReader();
    reader.MoveToContent();
    var inner = reader.ReadInnerXml();

    inner = inner.Replace("<see cref=\"T:", "<see cref=\"")
                 .Replace("<see cref=\"P:", "<see cref=\"")
                 .Replace("<see cref=\"M:", "<see cref=\"")
                 .Replace("<see cref=\"F:", "<see cref=\"")
                 .Replace("<see cref=\"E:", "<see cref=\"");

    inner = System.Text.RegularExpressions.Regex.Replace(
        inner, @"<see cref=""([^""]*)""\s*/>",
        m =>
        {
            var cref = m.Groups[1].Value;
            var lastDot = cref.LastIndexOf('.');
            return lastDot >= 0 ? $"`{cref[(lastDot + 1)..]}`" : $"`{cref}`";
        });

    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<c>(.*?)</c>", "`$1`");
    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<paramref name=""([^""]*)""\s*/>", "`$1`");
    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<typeparamref name=""([^""]*)""\s*/>", "`$1`");

    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<[^>]+>", "");

    var lines = inner.Split('\n').Select(l => l.Trim());
    return string.Join(" ", lines).Trim();
}

// --- Doc key helpers ---

string DocKey(Type type) => $"T:{type.FullName}";

string DocKeyProp(Type type, PropertyInfo prop) => $"P:{type.FullName}.{prop.Name}";

string DocKeyField(Type type, FieldInfo field) => $"F:{type.FullName}.{field.Name}";

string DocKeyMethod(Type type, MethodInfo method)
{
    var paramTypes = method.GetParameters()
        .Select(p => FormatDocParamType(p.ParameterType));
    var paramStr = string.Join(",", paramTypes);
    var name = method.IsGenericMethod
        ? $"{method.Name}``{method.GetGenericArguments().Length}"
        : method.Name;
    return paramStr.Length > 0
        ? $"M:{type.FullName}.{name}({paramStr})"
        : $"M:{type.FullName}.{name}";
}

string FormatDocParamType(Type t)
{
    if (t.IsByRef) return FormatDocParamType(t.GetElementType()!) + "@";
    if (t.IsPointer) return FormatDocParamType(t.GetElementType()!) + "*";
    if (t.IsGenericType)
    {
        var def = t.GetGenericTypeDefinition();
        var baseName = def.FullName?[..def.FullName.IndexOf('`')] ?? def.Name;
        var args = string.Join(",", t.GetGenericArguments().Select(FormatDocParamType));
        return $"{baseName}{{{args}}}";
    }
    if (t.IsGenericParameter) return $"``{t.GenericParameterPosition}";
    return t.FullName ?? t.Name;
}

// --- Type formatting ---

string FormatParameterType(ParameterInfo parameter)
{
    var type = parameter.ParameterType;
    if (!type.IsByRef)
        return FormatTypeName(type);

    var prefix = parameter.IsOut ? "out" : parameter.IsIn ? "in" : "ref";
    return $"{prefix} {FormatTypeName(type.GetElementType()!)}";
}

string FormatTypeName(Type t, bool qualified = true)
{
    if (t == typeof(void)) return "void";
    if (t == typeof(string)) return "string";
    if (t == typeof(bool)) return "bool";
    if (t == typeof(int)) return "int";
    if (t == typeof(uint)) return "uint";
    if (t == typeof(long)) return "long";
    if (t == typeof(ulong)) return "ulong";
    if (t == typeof(float)) return "float";
    if (t == typeof(double)) return "double";
    if (t == typeof(byte)) return "byte";
    if (t == typeof(sbyte)) return "sbyte";
    if (t == typeof(short)) return "short";
    if (t == typeof(ushort)) return "ushort";
    if (t == typeof(char)) return "char";
    if (t == typeof(decimal)) return "decimal";
    if (t == typeof(object)) return "object";
    if (t == typeof(nint)) return "nint";
    if (t == typeof(nuint)) return "nuint";

    if (t.IsByRef) return $"ref {FormatTypeName(t.GetElementType()!, qualified)}";
    if (t.IsPointer) return $"{FormatTypeName(t.GetElementType()!, qualified)}*";
    if (t.IsArray) return $"{FormatTypeName(t.GetElementType()!, qualified)}[]";

    if (Nullable.GetUnderlyingType(t) is { } underlying)
        return $"{FormatTypeName(underlying, qualified)}?";

    if (t.IsGenericType)
    {
        var name = t.Name.Contains('`') ? t.Name[..t.Name.IndexOf('`')] : t.Name;
        var args = string.Join(", ", t.GetGenericArguments().Select(a =>
            a.IsGenericParameter ? a.Name : FormatTypeName(a, qualified)));
        return $"{name}<{args}>";
    }

    return qualified ? (t.FullName ?? t.Name) : t.Name;
}

string FormatMethodName(MethodInfo method)
{
    if (!method.IsGenericMethod) return method.Name;
    var args = string.Join(", ", method.GetGenericArguments().Select(a => a.Name));
    return $"{method.Name}<{args}>";
}

string? FormatDefault(object? value, Type parameterType)
{
    if (value is null) return parameterType.IsValueType ? "default" : "null";
    if (value is bool b) return b ? "true" : "false";
    if (value is string s) return $"\"{s}\"";
    if (value is float f)
    {
        if (float.IsPositiveInfinity(f)) return "float.PositiveInfinity";
        if (float.IsNegativeInfinity(f)) return "float.NegativeInfinity";
        return f.ToString("R", CultureInfo.InvariantCulture);
    }
    if (value is double d)
    {
        if (double.IsPositiveInfinity(d)) return "double.PositiveInfinity";
        if (double.IsNegativeInfinity(d)) return "double.NegativeInfinity";
        return d.ToString("R", CultureInfo.InvariantCulture);
    }
    return Convert.ToString(value, CultureInfo.InvariantCulture);
}

bool IsCompilerGenerated(MemberInfo member) =>
    member.GetCustomAttributes().Any(a => a.GetType().Name == "CompilerGeneratedAttribute");

bool IsEditorHidden(MemberInfo member) =>
    member.GetCustomAttribute<EditorBrowsableAttribute>()?.State == EditorBrowsableState.Never;

// --- Data model ---

class DocEntry
{
    public string Summary { get; set; } = "";
    public string Remarks { get; set; } = "";
    public string Returns { get; set; } = "";
    public Dictionary<string, string> Params { get; set; } = [];
}

class ApiMetadata
{
    [JsonPropertyName("namespaces")]
    public Dictionary<string, NamespaceInfo> Namespaces { get; set; } = [];
}

class NamespaceInfo
{
    [JsonPropertyName("types")]
    public List<TypeInfo> Types { get; set; } = [];
}

class TypeInfo
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("fullName")] public string FullName { get; set; } = "";
    [JsonPropertyName("kind")] public string Kind { get; set; } = "";
    [JsonPropertyName("modifiers")] public List<string> Modifiers { get; set; } = [];
    [JsonPropertyName("baseType")] public string? BaseType { get; set; }
    [JsonPropertyName("interfaces")] public List<string> Interfaces { get; set; } = [];
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("remarks")] public string Remarks { get; set; } = "";
    [JsonPropertyName("properties")] public List<PropertyInfo2> Properties { get; set; } = [];
    [JsonPropertyName("methods")] public List<MethodInfo2> Methods { get; set; } = [];
    [JsonPropertyName("fields")] public List<FieldInfo2> Fields { get; set; } = [];
    [JsonPropertyName("events")] public List<EventInfo2> Events { get; set; } = [];
    [JsonPropertyName("enumValues")] public List<EnumValueInfo> EnumValues { get; set; } = [];
}

class PropertyInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("hasGet")] public bool HasGet { get; set; }
    [JsonPropertyName("hasSet")] public bool HasSet { get; set; }
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
}

class MethodInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("returnType")] public string ReturnType { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
    [JsonPropertyName("parameters")] public List<ParameterInfo2> Parameters { get; set; } = [];
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("returns")] public string Returns { get; set; } = "";
    [JsonPropertyName("declaredIn")] public string DeclaredIn { get; set; } = "";
}

class ParameterInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("doc")] public string Doc { get; set; } = "";
    [JsonPropertyName("isOptional")] public bool IsOptional { get; set; }
    [JsonPropertyName("defaultValue")] public string? DefaultValue { get; set; }
}

class FieldInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
    [JsonPropertyName("isReadOnly")] public bool IsReadOnly { get; set; }
}

class EventInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
}

class EnumValueInfo
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("value")] public long Value { get; set; }
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
}

[JsonSerializable(typeof(ApiMetadata))]
[JsonSourceGenerationOptions(
    WriteIndented = true,
    DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull)]
partial class JsonContext : JsonSerializerContext;
