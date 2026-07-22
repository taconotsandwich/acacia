#if ACACIA_EDITOR
using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Engine;

/// <summary>
/// Host tooling entry point for component catalogs and serialized field metadata.
/// This is an editor/build-time discovery path, not a gameplay runtime lookup path.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class ComponentDiscovery
{
    private const int DescriptorManifestSchemaV1 = 1;

    private static readonly JsonSerializerOptions SerializerOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
    };

    /// <summary>
    /// Discovers all Component subclasses and returns their metadata as JSON.
    /// If <paramref name="assemblyPathPtr"/> is non-null, the assembly at that
    /// path is loaded first so user-defined types are visible to reflection.
    /// </summary>
    [System.Runtime.InteropServices.UnmanagedCallersOnly]
    public static nint DiscoverAll(nint assemblyPathPtr, int assemblyPathLen, nint outLenPtr)
    {
        LoadAssemblyIfProvided(assemblyPathPtr, assemblyPathLen);

        var types = DiscoverComponentTypes();
        var json = JsonSerializer.SerializeToUtf8Bytes(types, SerializerOptions);
        var ptr = System.Runtime.InteropServices.Marshal.AllocHGlobal(json.Length);
        System.Runtime.InteropServices.Marshal.Copy(json, 0, ptr, json.Length);
        unsafe { *(int*)outLenPtr = json.Length; }
        return ptr;
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly]
    public static nint DiscoverDescriptorManifest(nint assemblyPathPtr, int assemblyPathLen, nint outLenPtr)
    {
        LoadAssemblyIfProvided(assemblyPathPtr, assemblyPathLen);

        var manifest = DiscoverDescriptorManifestJson();
        var json = System.Text.Encoding.UTF8.GetBytes(manifest);
        var ptr = System.Runtime.InteropServices.Marshal.AllocHGlobal(json.Length);
        System.Runtime.InteropServices.Marshal.Copy(json, 0, ptr, json.Length);
        unsafe { *(int*)outLenPtr = json.Length; }
        return ptr;
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly]
    public static void FreeResult(nint ptr)
    {
        System.Runtime.InteropServices.Marshal.FreeHGlobal(ptr);
    }

    /// <summary>
    /// Discovers all concrete Component and AcaciaData subclasses from loaded assemblies.
    /// Used by tooling and tests without going through the FFI boundary.
    /// </summary>
    internal static List<ComponentTypeInfo> DiscoverComponentTypes()
    {
        var result = new List<ComponentTypeInfo>();
        var generatedTypeKeys = new HashSet<string>();
        foreach (var generated in DiscoverGeneratedComponentTypes())
        {
            result.Add(generated);
            generatedTypeKeys.Add(TypeKey(generated.Namespace, generated.Name));
        }

        var componentType = typeof(Component);
        var dataType = typeof(AcaciaData);

        var assemblies = AppDomain.CurrentDomain.GetAssemblies();
        foreach (var assembly in assemblies)
        {
            var name = assembly.GetName().Name;
            if (name == null || name.StartsWith("System") || name.StartsWith("Microsoft"))
                continue;

            Type[] types;
            try { types = assembly.GetTypes(); }
            catch { continue; }

            foreach (var type in types)
            {
                if (type.IsAbstract || type.IsGenericType)
                    continue;
                if (!componentType.IsAssignableFrom(type) || type == componentType)
                    continue;
                if (generatedTypeKeys.Contains(TypeKey(type.Namespace ?? "", type.Name)))
                    continue;

                var info = BuildTypeInfo(type);
                result.Add(info);
            }

            foreach (var type in types)
            {
                if (type.IsAbstract || type.IsGenericType)
                    continue;
                if (!dataType.IsAssignableFrom(type) || type == dataType)
                    continue;
                // Guard: skip if also a Component subclass (shouldn't happen)
                if (componentType.IsAssignableFrom(type))
                    continue;

                var info = BuildDataTypeInfo(type);
                result.Add(info);
            }
        }

        return result;
    }

    internal static string DiscoverDescriptorManifestJson()
    {
        var componentJson = new List<string>();
        var seenIds = new HashSet<string>();

        foreach (var manifestJson in DiscoverGeneratedDescriptorManifestJsons())
        {
            foreach ((string id, string json) in ParseGeneratedDescriptorManifestV1(manifestJson))
            {
                if (!seenIds.Add(id))
                    throw new InvalidDataException(
                        $"generated descriptor manifests repeat component id '{id}'.");
                componentJson.Add(json);
            }
        }

        return "{\"schemaVersion\":" + DescriptorManifestSchemaV1 +
            ",\"components\":[" + string.Join(",", componentJson) + "]}";
    }

    internal static IReadOnlyList<(string Id, string Json)> ParseGeneratedDescriptorManifestV1(
        string manifestJson)
    {
        using var document = JsonDocument.Parse(manifestJson);
        JsonElement root = document.RootElement;
        RequireExactProperties(
            root,
            "generated descriptor manifest root",
            "schemaVersion",
            "components");

        if (!root.TryGetProperty("schemaVersion", out JsonElement schemaVersion) ||
            !schemaVersion.TryGetInt32(out int version) ||
            version != DescriptorManifestSchemaV1)
        {
            throw new InvalidDataException(
                "generated descriptor manifest schemaVersion is unsupported; expected v1.");
        }
        if (!root.TryGetProperty("components", out JsonElement components) ||
            components.ValueKind != JsonValueKind.Array)
        {
            throw new InvalidDataException(
                "generated descriptor manifest components must be an array.");
        }

        var parsed = new List<(string Id, string Json)>();
        foreach (JsonElement component in components.EnumerateArray())
        {
            RequireExactProperties(
                component,
                "generated descriptor component",
                "id",
                "key",
                "name",
                "displayName",
                "category",
                "classification",
                "required",
                "fields");
            string id = RequireNonEmptyString(component, "id");
            _ = RequireNonEmptyString(component, "key");
            _ = RequireNonEmptyString(component, "name");
            _ = RequireNonEmptyString(component, "displayName");
            _ = RequireNonEmptyString(component, "category");
            RequirePropertyKind(component, "classification", JsonValueKind.Object);
            RequirePropertyKind(component, "required", JsonValueKind.Array);
            RequirePropertyKind(component, "fields", JsonValueKind.Array);
            parsed.Add((id, component.GetRawText()));
        }
        return parsed;
    }

    private static void RequireExactProperties(
        JsonElement value,
        string context,
        params string[] expected)
    {
        if (value.ValueKind != JsonValueKind.Object)
            throw new InvalidDataException($"{context} must be an object.");

        var allowed = new HashSet<string>(expected, StringComparer.Ordinal);
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonProperty property in value.EnumerateObject())
        {
            if (!allowed.Contains(property.Name))
                throw new InvalidDataException(
                    $"{context} contains unexpected property '{property.Name}'.");
            if (!seen.Add(property.Name))
                throw new InvalidDataException(
                    $"{context} repeats property '{property.Name}'.");
        }
        if (seen.Count != allowed.Count)
        {
            string missing = string.Join(", ", allowed.Except(seen).Order());
            throw new InvalidDataException($"{context} omits required properties: {missing}.");
        }
    }

    private static string RequireNonEmptyString(JsonElement value, string propertyName)
    {
        if (!value.TryGetProperty(propertyName, out JsonElement property) ||
            property.ValueKind != JsonValueKind.String ||
            string.IsNullOrWhiteSpace(property.GetString()))
        {
            throw new InvalidDataException(
                $"generated descriptor component '{propertyName}' must be a non-empty string.");
        }
        return property.GetString()!;
    }

    private static void RequirePropertyKind(
        JsonElement value,
        string propertyName,
        JsonValueKind expected)
    {
        if (!value.TryGetProperty(propertyName, out JsonElement property) ||
            property.ValueKind != expected)
        {
            throw new InvalidDataException(
                $"generated descriptor component '{propertyName}' must be {expected}.");
        }
    }

    private static void LoadAssemblyIfProvided(nint assemblyPathPtr, int assemblyPathLen)
    {
        if (assemblyPathPtr == 0 || assemblyPathLen <= 0)
            return;

        var path = System.Runtime.InteropServices.Marshal.PtrToStringUTF8(
            assemblyPathPtr, assemblyPathLen);
        if (string.IsNullOrEmpty(path))
            return;

        try { System.Reflection.Assembly.LoadFrom(path); }
        catch { /* non-fatal: discovery continues without user types */ }
    }

    private static List<ComponentTypeInfo> DiscoverGeneratedComponentTypes()
    {
        var result = new List<ComponentTypeInfo>();
        foreach (var json in DiscoverGeneratedStringProperty("ComponentSchemasJson"))
        {
            try
            {
                var schemas = JsonSerializer.Deserialize<List<ComponentTypeInfo>>(json, SerializerOptions);
                if (schemas != null)
                    result.AddRange(schemas);
            }
            catch
            {
                // Reflection discovery below still handles tooling assemblies without valid generated data.
            }
        }
        return result;
    }

    private static List<string> DiscoverGeneratedDescriptorManifestJsons()
    {
        var result = new List<string>();
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            Type[] types;
            try { types = assembly.GetTypes(); }
            catch { continue; }

            foreach (var type in types)
            {
                if (type.FullName != "Acacia.Engine.GeneratedDescriptorManifest")
                    continue;
                result.Add(ReadRequiredGeneratedDescriptorManifestJson(type));
            }
        }
        return result;
    }

    internal static string ReadRequiredGeneratedDescriptorManifestJson(Type markerType)
    {
        var property = markerType.GetProperty(
            "DescriptorManifestJson",
            System.Reflection.BindingFlags.Static |
            System.Reflection.BindingFlags.Public |
            System.Reflection.BindingFlags.NonPublic);
        if (property?.GetValue(null) is not string json || string.IsNullOrWhiteSpace(json))
        {
            throw new InvalidDataException(
                $"generated descriptor manifest marker '{markerType.FullName}' requires a " +
                "nonempty string DescriptorManifestJson property.");
        }
        return json;
    }

    private static List<string> DiscoverGeneratedStringProperty(string propertyName)
    {
        var result = new List<string>();
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            Type[] types;
            try { types = assembly.GetTypes(); }
            catch { continue; }

            foreach (var type in types)
            {
                if (type.FullName != "Acacia.Engine.GeneratedDescriptorManifest")
                    continue;

                var property = type.GetProperty(
                    propertyName,
                    System.Reflection.BindingFlags.Static |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic);
                if (property?.GetValue(null) is string json && !string.IsNullOrWhiteSpace(json))
                    result.Add(json);
            }
        }
        return result;
    }

    private static string TypeKey(string ns, string name)
    {
        return string.IsNullOrEmpty(ns) ? name : ns + "." + name;
    }

    /// <summary>
    /// Returns the fields that should be exposed as serialized authoring data for a type.
    /// Rules: public fields + [SerializeField] private fields,
    /// excluding readonly/static/const/[NonSerialized] and base infrastructure fields.
    /// </summary>
    private static System.Reflection.FieldInfo[] GetInspectorFields(Type type, Type stopType)
    {
        var fields = type.GetFields(
            System.Reflection.BindingFlags.Instance |
            System.Reflection.BindingFlags.Public |
            System.Reflection.BindingFlags.NonPublic);

        return fields
            .Where(f =>
            {
                // Skip fields declared on infrastructure base classes
                if (f.DeclaringType == stopType
                    || f.DeclaringType == typeof(Component)
                    || f.DeclaringType == typeof(AcaciaScript))
                    return false;
                if (f.IsInitOnly) return false;   // readonly
                if (f.IsStatic) return false;
                if (f.IsLiteral) return false;     // const
                if (f.IsDefined(typeof(NonSerializedAttribute), false)) return false;
                if (!f.IsPublic && !f.IsDefined(typeof(SerializeFieldAttribute), false)) return false;
                if (MapFieldType(f.FieldType) == null) return false;
                return true;
            })
            .ToArray();
    }

    private static ComponentTypeInfo BuildTypeInfo(Type type)
    {
        var baseClass = type.BaseType?.Name ?? "Component";
        var fields = new List<ComponentFieldInfo>();

        var inspectorFields = GetInspectorFields(type, typeof(Component));

        foreach (var field in inspectorFields)
        {
            var fieldType = MapFieldType(field.FieldType);
            if (fieldType == null)
                continue;

            var defaultValue = GetDefaultValue(field.FieldType);
            var attributes = ScanAttributes(field);
            fields.Add(new ComponentFieldInfo
            {
                Name = field.Name,
                FieldType = fieldType,
                DefaultValue = defaultValue,
                Attributes = attributes,
            });
        }

        var requires = type.GetCustomAttributes(typeof(RequireComponentAttribute), true)
            .OfType<RequireComponentAttribute>()
            .Select(a => a.ComponentType.Name)
            .ToList();

        return new ComponentTypeInfo
        {
            Name = type.Name,
            Namespace = type.Namespace ?? "",
            BaseClass = baseClass,
            Fields = fields,
            Requires = requires,
        };
    }

    private static ComponentTypeInfo BuildDataTypeInfo(Type type)
    {
        var fields = new List<ComponentFieldInfo>();

        var inspectorFields = GetInspectorFields(type, typeof(AcaciaData));

        // Instantiate to read field default values (safe: no FFI in constructors)
        object? instance = null;
        try { instance = Activator.CreateInstance(type); }
        catch { /* fall back to static defaults */ }

        foreach (var field in inspectorFields)
        {
            var fieldType = MapFieldType(field.FieldType);
            if (fieldType == null)
                continue;

            object? defaultValue = null;
            if (instance != null)
                defaultValue = field.GetValue(instance);
            else
                defaultValue = GetDefaultValue(field.FieldType);

            var attributes = ScanAttributes(field);
            fields.Add(new ComponentFieldInfo
            {
                Name = field.Name,
                FieldType = fieldType,
                DefaultValue = defaultValue,
                Attributes = attributes,
            });
        }

        return new ComponentTypeInfo
        {
            Name = type.Name,
            Namespace = type.Namespace ?? "",
            BaseClass = "AcaciaData",
            Fields = fields,
        };
    }

    private static object? MapFieldType(Type type)
    {
        if (type == typeof(float)) return "Float";
        if (type == typeof(double)) return "Float";
        if (type == typeof(int)) return "Int";
        if (type == typeof(long)) return "Int";
        if (type == typeof(bool)) return "Bool";
        if (type == typeof(string)) return "String";
        if (type == typeof(byte)) return "U8";
        if (type == typeof(ulong)) return "U64";
        if (type.IsEnum) return new Dictionary<string, string[]> { ["Enum"] = Enum.GetNames(type) };
        if (type.Name == "Vector2" || type.Name == "Vec2") return "Vec2";
        if (type.Name == "Vector3" || type.Name == "Vec3") return "Vec3";
        if (type.Name == "Vector4" || type.Name == "Vec4") return "Vec4";
        if (type.Name == "Quaternion" || type.Name == "Quat") return "Quat";
        if (type.Name == "BVec3") return "BVec3";
        if (type.Name == "Color" || type.Name == "FfiColor" || type.Name == "Color32") return "Color";
        if (type.IsGenericType && type.GetGenericTypeDefinition() == typeof(AssetRef<>))
        {
            var assetType = type.GetGenericArguments()[0];
            return new Dictionary<string, string> { ["AssetRef"] = AssetReferenceKey(assetType) };
        }
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER3D
        if (typeof(Material).IsAssignableFrom(type)) return new Dictionary<string, string> { ["AssetRef"] = "Material" };
#endif
        return null;
    }

    private static string AssetReferenceKey(Type assetType) =>
        assetType.GetCustomAttributes(typeof(AssetCatalogTypeAttribute), false)
            .OfType<AssetCatalogTypeAttribute>()
            .SingleOrDefault()
            ?.Key
        ?? assetType.Name;

    private static object? GetDefaultValue(Type type)
    {
        // Return static defaults only. Do NOT instantiate Component subclasses
        // because their constructors call into FFI (NativeMethods).
        if (type == typeof(float)) return 0.0f;
        if (type == typeof(double)) return 0.0;
        if (type == typeof(int)) return 0;
        if (type == typeof(long)) return 0L;
        if (type == typeof(bool)) return false;
        if (type == typeof(string)) return "";
        if (type == typeof(byte)) return (byte)0;
        if (type == typeof(ulong)) return 0UL;
        if (type.IsEnum)
        {
            var values = Enum.GetValues(type);
            return values.Length > 0 ? Enum.GetName(type, values.GetValue(0)!) : null;
        }
        return null;
    }

    private static List<object> ScanAttributes(System.Reflection.FieldInfo field)
    {
        var result = new List<object>();
        foreach (var attr in field.GetCustomAttributes(true))
        {
            var attrType = attr.GetType();
            var name = attrType.Name;

            if (name == "HideInInspectorAttribute")
            {
                result.Add(new { kind = "HideInInspector" });
            }
            else if (name == "ReadOnlyAttribute" && attrType.Namespace != "System")
            {
                result.Add(new { kind = "ReadOnly" });
            }
            else if (name == "DelayedAttribute")
            {
                result.Add(new { kind = "Delayed" });
            }
            else if (name == "RangeAttribute")
            {
                var min = GetAttrProp<float>(attr, "Min");
                var max = GetAttrProp<float>(attr, "Max");
                result.Add(new { kind = "Range", min = (double)min, max = (double)max });
            }
            else if (name == "MinAttribute")
            {
                var value = GetAttrProp<float>(attr, "Value");
                result.Add(new { kind = "Min", value = (double)value });
            }
            else if (name == "MaxAttribute")
            {
                var value = GetAttrProp<float>(attr, "Value");
                result.Add(new { kind = "Max", value = (double)value });
            }
            else if (name == "HeaderAttribute")
            {
                var text = GetAttrProp<string>(attr, "Text") ?? "";
                result.Add(new { kind = "Header", text });
            }
            else if (name == "TooltipAttribute")
            {
                var text = GetAttrProp<string>(attr, "Text") ?? "";
                result.Add(new { kind = "Tooltip", text });
            }
            else if (name == "SpaceAttribute")
            {
                var height = GetAttrProp<float>(attr, "Height");
                result.Add(new { kind = "Space", height = (double)height });
            }
            else if (name == "ShowIfAttribute")
            {
                var field2 = GetAttrProp<string>(attr, "ConditionField") ?? "";
                result.Add(new { kind = "ShowIf", field = field2 });
            }
            else if (name == "InspectorNameAttribute")
            {
                var displayName = GetAttrProp<string>(attr, "DisplayName") ?? "";
                result.Add(new { kind = "InspectorName", display_name = displayName });
            }
            else if (name == "InspectorOrderAttribute")
            {
                var order = GetAttrProp<int>(attr, "Order");
                result.Add(new { kind = "InspectorOrder", order });
            }
            else if (name == "TextAreaAttribute")
            {
                var minLines = GetAttrProp<int>(attr, "MinLines");
                var maxLines = GetAttrProp<int>(attr, "MaxLines");
                result.Add(new { kind = "TextArea", min_lines = minLines, max_lines = maxLines });
            }
            else if (name == "ColorUsageAttribute")
            {
                var showAlpha = GetAttrProp<bool>(attr, "ShowAlpha");
                var hdr = GetAttrProp<bool>(attr, "Hdr");
                result.Add(new { kind = "ColorUsage", show_alpha = showAlpha, hdr });
            }
            else if (name == "GroupAttribute")
            {
                var label = GetAttrProp<string>(attr, "Label") ?? "";
                result.Add(new { kind = "Group", label });
            }
            else if (name == "EndGroupAttribute")
            {
                result.Add(new { kind = "EndGroup" });
            }
            else if (name == "FilePathAttribute")
            {
                var filter = GetAttrProp<string>(attr, "Filter") ?? "";
                result.Add(new { kind = "FilePath", filter });
            }
            else if (name == "DirPathAttribute")
            {
                result.Add(new { kind = "DirPath" });
            }
            else if (name == "BitmaskAttribute")
            {
                var names = GetAttrProp<string[]>(attr, "Names") ?? Array.Empty<string>();
                result.Add(new { kind = "Flags", names });
            }
        }
        return result;
    }

    private static T GetAttrProp<T>(object attr, string propName)
    {
        var prop = attr.GetType().GetProperty(propName);
        if (prop == null) return default!;
        var val = prop.GetValue(attr);
        if (val is T typed) return typed;
        return default!;
    }
}

internal class ComponentTypeInfo
{
    public string Name { get; set; } = "";
    public string Namespace { get; set; } = "";
    public string BaseClass { get; set; } = "";
    public List<ComponentFieldInfo> Fields { get; set; } = new();
    public List<string> Requires { get; set; } = new();
}

internal class ComponentFieldInfo
{
    public string Name { get; set; } = "";
    public object FieldType { get; set; } = "";
    public object? DefaultValue { get; set; }
    public List<object> Attributes { get; set; } = new();
}
#endif
