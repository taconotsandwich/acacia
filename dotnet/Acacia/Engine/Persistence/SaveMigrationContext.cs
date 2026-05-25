namespace Acacia.Engine.Persistence;

public sealed class SaveMigrationContext
{
    private readonly Dictionary<string, PersistenceCodec.FieldPayload> _fields;

    internal SaveMigrationContext(byte[] encodedFields)
    {
        _fields = PersistenceCodec.DecodeFieldMap(encodedFields);
    }

    public void RenameField(string oldName, string newName)
    {
        string oldKey = ResolveRequiredKey(oldName);
        var value = _fields[oldKey];
        _fields.Remove(oldKey);
        _fields[PersistenceCodec.StorageName(newName)] = value;
    }

    public void RemoveField(string name)
    {
        if (TryResolveKey(name, out var key))
            _fields.Remove(key);
    }

    public void AddField(string name, object defaultValue)
    {
        _fields[PersistenceCodec.StorageName(name)] =
            PersistenceCodec.EncodeUntypedField(defaultValue, name);
    }

    public void TransformBool(string name, Func<bool, bool> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeBool);
    }

    public void TransformInt(string name, Func<int, int> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeInt32);
    }

    public void TransformLong(string name, Func<long, long> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeInt64);
    }

    public void TransformFloat(string name, Func<float, float> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeFloat32);
    }

    public void TransformDouble(string name, Func<double, double> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeFloat64);
    }

    public void TransformString(string name, Func<string, string> transform)
    {
        Transform(name, transform, PersistenceCodec.DecodeString);
    }

    public int GetInt(string name)
    {
        return PersistenceCodec.DecodeInt32(_fields[ResolveRequiredKey(name)]);
    }

    public long GetLong(string name)
    {
        return PersistenceCodec.DecodeInt64(_fields[ResolveRequiredKey(name)]);
    }

    public float GetFloat(string name)
    {
        return PersistenceCodec.DecodeFloat32(_fields[ResolveRequiredKey(name)]);
    }

    public double GetDouble(string name)
    {
        return PersistenceCodec.DecodeFloat64(_fields[ResolveRequiredKey(name)]);
    }

    public bool GetBool(string name)
    {
        return PersistenceCodec.DecodeBool(_fields[ResolveRequiredKey(name)]);
    }

    public string GetString(string name)
    {
        return PersistenceCodec.DecodeString(_fields[ResolveRequiredKey(name)]);
    }

    internal byte[] ToBytes()
    {
        return PersistenceCodec.EncodeFieldMap(_fields);
    }

    private void Transform<T>(
        string name,
        Func<T, T> transform,
        Func<PersistenceCodec.FieldPayload, T> decode)
    {
        ArgumentNullException.ThrowIfNull(transform);
        string key = ResolveRequiredKey(name);
        T current = decode(_fields[key]);
        _fields[key] = PersistenceCodec.EncodeUntypedField(transform(current)!, name);
    }

    private string ResolveRequiredKey(string name)
    {
        if (TryResolveKey(name, out var key))
            return key;
        throw new KeyNotFoundException($"Save field '{name}' was not found.");
    }

    private bool TryResolveKey(string name, out string key)
    {
        if (_fields.ContainsKey(name))
        {
            key = name;
            return true;
        }

        string storageName = PersistenceCodec.StorageName(name);
        if (_fields.ContainsKey(storageName))
        {
            key = storageName;
            return true;
        }

        key = string.Empty;
        return false;
    }
}
