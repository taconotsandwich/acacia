using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private static readonly ConditionalWeakTable<AcaciaScript, ScriptReferenceCollectionStorageBackend>
        ScriptBackends = new();
    private static readonly ConditionalWeakTable<IAcaciaReferenceObject, ScriptReferenceCollectionStorageBackend>
        ReferenceBackends = new();

    private readonly AcaciaScript? _scriptOwner;
    private readonly IAcaciaReferenceObject? _referenceOwner;
    private readonly Func<ScriptReferenceCapturedMutation, ulong> _submitMutation;

    private ScriptReferenceCollectionStorageBackend(
        AcaciaScript scriptOwner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        _scriptOwner = scriptOwner;
        _submitMutation = submitMutation;
    }

    private ScriptReferenceCollectionStorageBackend(
        IAcaciaReferenceObject referenceOwner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        _referenceOwner = referenceOwner;
        _submitMutation = submitMutation;
    }

    internal static ScriptReferenceCollectionStorageBackend For(AcaciaScript owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        return ScriptBackends.GetValue(
            owner,
            static key => new ScriptReferenceCollectionStorageBackend(
                key,
                mutation => ScriptReferenceRuntime.SubmitCapturedMutation(key, mutation)));
    }

    internal static ScriptReferenceCollectionStorageBackend For(IAcaciaReferenceObject owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        return ReferenceBackends.GetValue(
            owner,
            static key => new ScriptReferenceCollectionStorageBackend(
                key,
                mutation => ScriptReferenceRuntime.SubmitCapturedMutation(key, mutation)));
    }

    internal static ScriptReferenceCollectionStorageBackend ForTests(
        IAcaciaReferenceObject owner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(submitMutation);
        return new ScriptReferenceCollectionStorageBackend(owner, submitMutation);
    }

    internal static ScriptReferenceCollectionStorageBackend ForTests(
        AcaciaScript owner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(submitMutation);
        return new ScriptReferenceCollectionStorageBackend(owner, submitMutation);
    }

    internal int ReadReferenceArrayLength<T>(uint fieldId, string fieldName)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayLength(fieldId, fieldName, codec);
    }

    internal T? ReadReferenceArrayElement<T>(uint fieldId, string fieldName, int index)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayElement(fieldId, fieldName, index, codec);
    }

    internal void WriteReferenceArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T? value)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        WriteArrayElement<T>(fieldId, fieldName, index, value!, codec);
    }

    internal void ReplaceWholeReferenceArray<T>(uint fieldId, string fieldName, T[]? values)
        where T : class
        => ReplaceWholeArray(fieldId, fieldName, values, ScriptCollectionCodec<T>.CreateReferenceRid());

    internal int ReadArrayLength<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName).Count;

    internal T ReadArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        return Decode(
            codec,
            array.Elements[index],
            fieldId,
            array.WireOffsets[index],
            fieldName,
            ReferenceFieldRole.DynamicElement);
    }

    internal void WriteArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        T[] values = DecodeSequence(
            array,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        values[index] = value!;
        ReplaceSequence(fieldId, fieldName, array.Payload, values, codec);
    }

    internal void ReplaceWholeArray<T>(
        uint fieldId,
        string fieldName,
        T[]? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                codec.RequiresReferenceContext);
            return;
        }
        ReplaceSequence(fieldId, fieldName, current.Payload, values, codec);
    }

    internal T ReadDynamicValue<T>(string fieldName, ScriptCollectionCodec<T> codec)
    {
        byte[] payload = ReadPayload(fieldName);
        int length;
        try
        {
            length = codec.GetStandaloneLength(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, "dynamic value payload is invalid", error);
        }
        if (length != payload.Length)
            throw Malformed(fieldName, "dynamic value payload contains trailing bytes");
        return Decode(codec, payload, fieldName, ReferenceFieldRole.DynamicValue);
    }

    internal T ReadDynamicValue<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        byte[] payload = ReadPayload(
            fieldId,
            fieldName,
            codec.RequiresReferenceContext);
        int length;
        try
        {
            length = codec.GetStandaloneLength(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, "dynamic value payload is invalid", error);
        }
        if (length != payload.Length)
            throw Malformed(fieldName, "dynamic value payload contains trailing bytes");
        return Decode(
            codec,
            payload,
            fieldId,
            wireOffset: 0,
            fieldName,
            ReferenceFieldRole.DynamicValue);
    }

    internal void WriteDynamicValue<T>(
        string fieldName,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        byte[] current = ReadPayload(fieldName);
        ApplyMutation(fieldName, current, writer => codec.WriteDetachedValue(writer, value));
    }

    internal void WriteDynamicValue<T>(
        uint fieldId,
        string fieldName,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        byte[] current = ReadPayload(
            fieldId,
            fieldName,
            codec.RequiresReferenceContext);
        ApplyMutation(
            fieldId,
            fieldName,
            current,
            codec.RequiresReferenceContext,
            writer => codec.WriteDetachedValue(writer, value));
    }

    internal int ReadArrayLength<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => RequirePresentArray(ParseSequence(fieldName, codec), fieldName).Count;

    internal T ReadArrayElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        return Decode(codec, array.Elements[index], fieldName, ReferenceFieldRole.DynamicElement);
    }

    internal void WriteArrayElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        T[] values = DecodeSequence(array, codec, fieldName, ReferenceFieldRole.DynamicElement);
        values[index] = value!;
        ReplaceSequence(fieldName, array.Payload, values, codec);
    }

    internal void ReplaceWholeArray<T>(
        string fieldName,
        T[]? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ReplaceSequence(fieldName, current.Payload, values, codec);
    }

    internal T[]? ReadWholeArray<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        return current.IsNull
            ? null
            : DecodeSequence(
                current,
                codec,
                fieldName,
                ReferenceFieldRole.DynamicElement);
    }

    internal T[]? ReadWholeArray<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        return current.IsNull
            ? null
            : DecodeSequence(
                current,
                codec,
                fieldId,
                fieldName,
                ReferenceFieldRole.DynamicElement);
    }

    internal List<T>? ReadWholeList<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        T[]? values = ReadWholeArray(fieldName, codec);
        return values is null ? null : new List<T>(values);
    }

    internal List<T>? ReadWholeList<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        T[]? values = ReadWholeArray(fieldId, fieldName, codec);
        return values is null ? null : new List<T>(values);
    }

    internal Dictionary<TKey, TValue>? ReadWholeDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldName, keyCodec, valueCodec);
        if (current.IsNull)
            return null;
        var result = new Dictionary<TKey, TValue>(
            current.Count,
            keyCodec.Comparer);
        foreach (ParsedDictionaryEntry entry in current.Entries)
        {
            result.Add(
                keyCodec.Decode(entry.Key),
                Decode(
                    valueCodec,
                    entry.Value,
                    fieldName,
                    ReferenceFieldRole.DynamicValue));
        }
        return result;
    }

    internal Dictionary<TKey, TValue>? ReadWholeDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldId, fieldName, keyCodec, valueCodec);
        if (current.IsNull)
            return null;
        var result = new Dictionary<TKey, TValue>(
            current.Count,
            keyCodec.Comparer);
        foreach (ParsedDictionaryEntry entry in current.Entries)
        {
            result.Add(
                keyCodec.Decode(entry.Key),
                Decode(
                    valueCodec,
                    entry.Value,
                    fieldId,
                    entry.ValueWireOffset,
                    fieldName,
                    ReferenceFieldRole.DynamicValue));
        }
        return result;
    }

    internal HashSet<T>? ReadWholeSet<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldName, codec);
        if (current.IsNull)
            return null;
        var result = new HashSet<T>(codec.Comparer);
        foreach (byte[] element in current.Elements)
        {
            if (!result.Add(Decode(
                    codec,
                    element,
                    fieldName,
                    ReferenceFieldRole.DynamicElement)))
            {
                throw Malformed(fieldName, "set elements are duplicates after managed resolution");
            }
        }
        return result;
    }

    internal HashSet<T>? ReadWholeSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldId, fieldName, codec);
        if (current.IsNull)
            return null;
        var result = new HashSet<T>(codec.Comparer);
        for (int index = 0; index < current.Elements.Length; index++)
        {
            if (!result.Add(Decode(
                    codec,
                    current.Elements[index],
                    fieldId,
                    current.WireOffsets[index],
                    fieldName,
                    ReferenceFieldRole.DynamicElement)))
            {
                throw Malformed(fieldName, "set elements are duplicates after managed resolution");
            }
        }
        return result;
    }

    internal void ReplaceWholeList<T>(
        string fieldName,
        IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ReplaceSequence(fieldName, current.Payload, values, codec);
    }

    internal void ReplaceWholeList<T>(
        uint fieldId,
        string fieldName,
        IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                codec.RequiresReferenceContext);
            return;
        }
        ReplaceSequence(fieldId, fieldName, current.Payload, values, codec);
    }
}
