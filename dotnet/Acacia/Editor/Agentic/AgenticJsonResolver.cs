using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Editor.Agentic;

// The default resolver's process-wide emitted-accessor cache retains collectible
// plugin types. Build their contracts with session-owned reflection delegates.
internal sealed class AgenticJsonResolver : IJsonTypeInfoResolver
{
    private readonly DefaultJsonTypeInfoResolver _shared = new();

    public JsonTypeInfo? GetTypeInfo(Type type, JsonSerializerOptions options)
    {
        if (!type.IsCollectible)
            return _shared.GetTypeInfo(type, options);
        var info = JsonTypeInfo.CreateJsonTypeInfo(type, options);
        if (info.Kind == JsonTypeInfoKind.Object)
            return (JsonTypeInfo)
                typeof(AgenticJsonResolver)
                    .GetMethod(nameof(ObjectInfo), BindingFlags.NonPublic | BindingFlags.Static)!
                    .MakeGenericMethod(type)
                    .Invoke(null, [options])!;
        if (info.Kind is JsonTypeInfoKind.Enumerable or JsonTypeInfoKind.Dictionary)
        {
            var concrete = type;
            if (type.IsInterface && type.IsGenericType)
            {
                var generic = type.GetGenericTypeDefinition();
                if (generic == typeof(IDictionary<,>) || generic == typeof(IReadOnlyDictionary<,>))
                    concrete = typeof(Dictionary<,>).MakeGenericType(type.GenericTypeArguments);
                else if (
                    generic == typeof(IEnumerable<>)
                    || generic == typeof(ICollection<>)
                    || generic == typeof(IList<>)
                    || generic == typeof(IReadOnlyCollection<>)
                    || generic == typeof(IReadOnlyList<>)
                )
                    concrete = typeof(List<>).MakeGenericType(type.GenericTypeArguments);
            }
            if (concrete.GetConstructor(Type.EmptyTypes) is { } constructor)
                info.CreateObject = () => constructor.Invoke(null);
        }
        return info;
    }

    private static JsonTypeInfo<T> ObjectInfo<T>(JsonSerializerOptions options)
        where T : notnull
    {
        var type = typeof(T);
        var constructors = type.GetConstructors(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
        var constructor = constructors.SingleOrDefault(candidate =>
            candidate.IsDefined(typeof(JsonConstructorAttribute))
        ) ?? type.GetConstructor(Type.EmptyTypes);
        var publicConstructors = constructors.Where(candidate => candidate.IsPublic).ToArray();
        if (constructor is null && !type.IsValueType && publicConstructors.Length == 1)
            constructor = publicConstructors[0];
        var parameters = constructor?.GetParameters() ?? [];
        var nullability = new NullabilityInfoContext();
        return JsonMetadataServices.CreateObjectInfo<T>(
            options,
            new JsonObjectInfoValues<T>
            {
                ObjectCreator =
                    parameters.Length != 0 ? null
                    : constructor is not null ? () => (T)constructor.Invoke(null)
                    : type.IsValueType ? () => default!
                    : null,
                ObjectWithParameterizedConstructorCreator =
                    parameters.Length == 0 ? null : values => (T)constructor!.Invoke(values[..parameters.Length]),
                ConstructorParameterMetadataInitializer = () =>
                    parameters
                        .Select(parameter => new JsonParameterInfoValues
                        {
                            Name = parameter.Name!,
                            ParameterType = parameter.ParameterType,
                            Position = parameter.Position,
                            HasDefaultValue = parameter.HasDefaultValue,
                            DefaultValue = parameter.HasDefaultValue ? parameter.DefaultValue : null,
                            IsNullable = nullability.Create(parameter).ReadState != NullabilityState.NotNull,
                        })
                        .ToArray(),
                PropertyMetadataInitializer = _ => Properties(type, options, nullability),
            }
        );
    }

    private static JsonPropertyInfo[] Properties(
        Type type,
        JsonSerializerOptions options,
        NullabilityInfoContext nullability
    )
    {
        var properties = new List<JsonPropertyInfo>();
        foreach (var member in type.GetMembers(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic))
        {
            Type memberType;
            NullabilityInfo nullable;
            Func<object, object?>? get;
            Action<object, object?>? set;
            var include = member.IsDefined(typeof(JsonIncludeAttribute));
            var ignore = member.GetCustomAttribute<JsonIgnoreAttribute>()?.Condition;
            if (ignore == JsonIgnoreCondition.Always)
                continue;
            if (
                member is PropertyInfo property
                && property.GetIndexParameters().Length == 0
                && (include || property.GetMethod?.IsPublic == true || property.SetMethod?.IsPublic == true)
            )
            {
                memberType = property.PropertyType;
                nullable = nullability.Create(property);
                get = property.GetMethod is { } getter && (getter.IsPublic || include) ? property.GetValue : null;
                set = property.SetMethod is { } setter && (setter.IsPublic || include) ? property.SetValue : null;
            }
            else if (member is FieldInfo field && (include || (field.IsPublic && options.IncludeFields)))
            {
                memberType = field.FieldType;
                nullable = nullability.Create(field);
                get = field.GetValue;
                set = field.IsInitOnly ? null : field.SetValue;
            }
            else
                continue;
            var info = (JsonPropertyInfo)
                typeof(AgenticJsonResolver)
                    .GetMethod(nameof(Property), BindingFlags.NonPublic | BindingFlags.Static)!
                    .MakeGenericMethod(memberType)
                    .Invoke(null, [options, member, get, set, ignore])!;
            info.IsRequired =
                member.IsDefined(typeof(JsonRequiredAttribute)) || member.IsDefined(typeof(RequiredMemberAttribute));
            info.IsGetNullable = nullable.ReadState != NullabilityState.NotNull;
            info.IsSetNullable = nullable.WriteState != NullabilityState.NotNull;
            properties.Add(info);
        }
        return properties.ToArray();
    }

    private static JsonPropertyInfo Property<T>(
        JsonSerializerOptions options,
        MemberInfo member,
        Func<object, object?>? get,
        Action<object, object?>? set,
        JsonIgnoreCondition? ignore
    ) =>
        JsonMetadataServices.CreatePropertyInfo(
            options,
            new JsonPropertyInfoValues<T>
            {
                IsProperty = member is PropertyInfo,
                IsPublic = true,
                HasJsonInclude = member.IsDefined(typeof(JsonIncludeAttribute)),
                DeclaringType = member.DeclaringType!,
                PropertyName = member.Name,
                JsonPropertyName = member.GetCustomAttribute<JsonPropertyNameAttribute>()?.Name,
                Getter = get is null ? null : target => (T)get(target)!,
                Setter = set is null ? null : (target, value) => set(target, value),
                IgnoreCondition = ignore,
            }
        );
}
