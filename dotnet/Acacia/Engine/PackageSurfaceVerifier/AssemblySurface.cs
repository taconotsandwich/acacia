using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Collections.Immutable;

internal sealed class AssemblySurface
{
    public HashSet<string> Types { get; } = new(StringComparer.Ordinal);
    public HashSet<string> PublicTypes { get; } = new(StringComparer.Ordinal);
    public Dictionary<string, HashSet<string>> Members { get; } = new(StringComparer.Ordinal);
    public Dictionary<string, HashSet<string>> PublicMembers { get; } = new(StringComparer.Ordinal);

    public static AssemblySurface Read(string path)
    {
        using FileStream stream = File.OpenRead(path);
        using PEReader pe = new(stream);
        MetadataReader reader = pe.GetMetadataReader();
        AssemblySurface surface = new();
        Dictionary<string, string> bases = new(StringComparer.Ordinal);
        foreach (TypeDefinitionHandle handle in reader.TypeDefinitions)
        {
            TypeDefinition type = reader.GetTypeDefinition(handle);
            string name = Name(reader, handle);
            if (!type.BaseType.IsNil)
                bases[name] = new TypeNames().Resolve(reader, type.BaseType);
            surface.Types.Add(name);
            if (Visible(reader, handle)) surface.PublicTypes.Add(name);
            HashSet<string> members = new(StringComparer.Ordinal);
            HashSet<string> publicMembers = new(StringComparer.Ordinal);
            void Add(string member, bool isPublic)
            {
                members.Add(member);
                if (isPublic) publicMembers.Add(member);
            }
            foreach (FieldDefinitionHandle fieldHandle in type.GetFields())
            {
                FieldDefinition field = reader.GetFieldDefinition(fieldHandle);
                Add(reader.GetString(field.Name),
                    (field.Attributes & FieldAttributes.FieldAccessMask) == FieldAttributes.Public);
            }
            foreach (MethodDefinitionHandle methodHandle in type.GetMethods())
                Add(reader.GetString(reader.GetMethodDefinition(methodHandle).Name), PublicMethod(reader, methodHandle));
            foreach (PropertyDefinitionHandle propertyHandle in type.GetProperties())
            {
                PropertyDefinition property = reader.GetPropertyDefinition(propertyHandle);
                PropertyAccessors accessors = property.GetAccessors();
                Add(reader.GetString(property.Name),
                    PublicMethod(reader, accessors.Getter) || PublicMethod(reader, accessors.Setter));
            }
            foreach (EventDefinitionHandle eventHandle in type.GetEvents())
            {
                EventDefinition eventDefinition = reader.GetEventDefinition(eventHandle);
                EventAccessors accessors = eventDefinition.GetAccessors();
                Add(reader.GetString(eventDefinition.Name),
                    PublicMethod(reader, accessors.Adder) || PublicMethod(reader, accessors.Remover));
            }
            surface.Members[name] = members;
            surface.PublicMembers[name] = publicMembers;
        }
        foreach (string name in surface.Types)
        {
            HashSet<string> visited = new(StringComparer.Ordinal) { name };
            string current = name;
            while (bases.TryGetValue(current, out string? parent) && visited.Add(parent))
            {
                if (surface.PublicMembers.TryGetValue(parent, out HashSet<string>? inherited))
                    surface.PublicMembers[name].UnionWith(inherited);
                current = parent;
            }
        }
        return surface;
    }

    private static bool PublicMethod(MetadataReader reader, MethodDefinitionHandle handle) =>
        !handle.IsNil && (reader.GetMethodDefinition(handle).Attributes & MethodAttributes.MemberAccessMask)
            == MethodAttributes.Public;

    private static string Name(MetadataReader reader, TypeDefinitionHandle handle)
    {
        TypeDefinition type = reader.GetTypeDefinition(handle);
        string name = reader.GetString(type.Name);
        TypeDefinitionHandle parent = type.GetDeclaringType();
        if (!parent.IsNil) return $"{Name(reader, parent)}+{name}";
        string space = reader.GetString(type.Namespace);
        return space.Length == 0 ? name : $"{space}.{name}";
    }

    private static bool Visible(MetadataReader reader, TypeDefinitionHandle handle)
    {
        TypeDefinition type = reader.GetTypeDefinition(handle);
        TypeAttributes visibility = type.Attributes & TypeAttributes.VisibilityMask;
        TypeDefinitionHandle parent = type.GetDeclaringType();
        return parent.IsNil ? visibility == TypeAttributes.Public
            : visibility == TypeAttributes.NestedPublic && Visible(reader, parent);
    }

    private sealed class TypeNames : ISignatureTypeProvider<string, object?>
    {
        public string Resolve(MetadataReader reader, EntityHandle handle) => handle.Kind switch
        {
            HandleKind.TypeDefinition => Name(reader, (TypeDefinitionHandle)handle),
            HandleKind.TypeReference => GetTypeFromReference(reader, (TypeReferenceHandle)handle, 0),
            HandleKind.TypeSpecification => GetTypeFromSpecification(reader, null, (TypeSpecificationHandle)handle, 0),
            _ => string.Empty,
        };

        public string GetTypeFromDefinition(MetadataReader reader, TypeDefinitionHandle handle, byte rawTypeKind) => Name(reader, handle);
        public string GetTypeFromReference(MetadataReader reader, TypeReferenceHandle handle, byte rawTypeKind)
        {
            TypeReference type = reader.GetTypeReference(handle);
            string name = reader.GetString(type.Name);
            if (type.ResolutionScope.Kind == HandleKind.TypeReference)
                return $"{GetTypeFromReference(reader, (TypeReferenceHandle)type.ResolutionScope, 0)}+{name}";
            string space = reader.GetString(type.Namespace);
            return space.Length == 0 ? name : $"{space}.{name}";
        }
        public string GetTypeFromSpecification(MetadataReader reader, object? context, TypeSpecificationHandle handle, byte rawTypeKind) =>
            reader.GetTypeSpecification(handle).DecodeSignature(this, context);
        public string GetGenericInstantiation(string type, ImmutableArray<string> arguments) => type;
        public string GetArrayType(string type, ArrayShape shape) => type;
        public string GetSZArrayType(string type) => type;
        public string GetByReferenceType(string type) => type;
        public string GetPointerType(string type) => type;
        public string GetPinnedType(string type) => type;
        public string GetModifiedType(string modifier, string type, bool required) => type;
        public string GetGenericMethodParameter(object? context, int index) => string.Empty;
        public string GetGenericTypeParameter(object? context, int index) => string.Empty;
        public string GetPrimitiveType(PrimitiveTypeCode type) => type.ToString();
        public string GetFunctionPointerType(MethodSignature<string> signature) => string.Empty;
    }
}
