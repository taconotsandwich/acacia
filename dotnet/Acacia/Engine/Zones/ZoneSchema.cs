namespace Acacia.Engine.Zones;

public sealed class ZoneSchema
{
    public string TypeName { get; }
    public ZoneResolveMode ResolveMode { get; }
    public IReadOnlyList<ZoneFieldSchema> Fields { get; }

    public ZoneSchema(string typeName, ZoneResolveMode resolveMode, IEnumerable<ZoneFieldSchema> fields)
    {
        TypeName = typeName;
        ResolveMode = resolveMode;
        Fields = Array.AsReadOnly(fields.ToArray());
        Validate();
    }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(TypeName) || !EnumGuards.IsDefined(ResolveMode))
        {
            throw new ZoneError(
                ZoneErrorCode.InvalidSchema,
                "Invalid type identity or resolve mode.",
                typeName: TypeName
            );
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (ZoneFieldSchema field in Fields)
        {
            if (!names.Add(field.Name))
            {
                throw new ZoneError(
                    ZoneErrorCode.InvalidSchema,
                    "Duplicate field.",
                    typeName: TypeName,
                    field: field.Name
                );
            }
            field.Validate();
        }
    }
}
