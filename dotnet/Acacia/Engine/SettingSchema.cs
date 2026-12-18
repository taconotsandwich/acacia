namespace Acacia.Engine;

public sealed class SettingSchema
{
    public string TypeName { get; }
    public IReadOnlyList<SettingField> Fields { get; }

    public SettingSchema(string typeName, IEnumerable<SettingField> fields)
    {
        TypeName = typeName;
        Fields = Array.AsReadOnly(fields.ToArray());
        Validate();
    }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(TypeName))
        {
            throw new SettingError(SettingErrorCode.InvalidSchema, "Invalid type identity.", typeName: TypeName);
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (SettingField field in Fields)
        {
            if (!names.Add(field.Name))
            {
                throw new SettingError(
                    SettingErrorCode.InvalidSchema,
                    "Duplicate field.",
                    typeName: TypeName,
                    field: field.Name
                );
            }
            field.Validate();
        }
        var former = new HashSet<string>(StringComparer.Ordinal);
        foreach (SettingField field in Fields)
        {
            foreach (string name in field.FormerNames)
            {
                if (names.Contains(name) || !former.Add(name))
                {
                    throw new SettingError(
                        SettingErrorCode.InvalidSchema,
                        "A former name clashes with another field name.",
                        typeName: TypeName,
                        field: field.Name
                    );
                }
            }
        }
    }

    internal int FieldIndex(string name)
    {
        for (int i = 0; i < Fields.Count; i++)
        {
            if (Fields[i].Name == name)
                return i;
        }
        for (int i = 0; i < Fields.Count; i++)
        {
            if (Fields[i].FormerNames.Contains(name))
                return i;
        }
        return -1;
    }
}
