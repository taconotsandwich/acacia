using System.ComponentModel;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Reads the keyframe values of a property track from a timeline document. The built-in curve
/// types, <c>bool</c> and <c>int</c> have their own; an enum or an <see cref="AssetRef{T}"/>
/// gets one from <see cref="TimelineKeyReader"/>.
/// </summary>
/// <typeparam name="T">The keyframe value type.</typeparam>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class TimelineKeyReader<T>
{
    internal TimelineKeyReader(TimelineTomlLoader.CurveValueReader<T> read) => Read = read;

    internal TimelineTomlLoader.CurveValueReader<T> Read { get; }
}

/// <summary>
/// CurveKey readers for the property track value types without a built-in one, passed to
/// <see
///   cref="TimelineRegistry.RegisterPropertyTrack{TBinder, TValue}(string, TrackTypeId, TimelineKeyReader{TValue})"
/// />.
/// Every read failure throws a <see cref="FormatException"/> naming the key.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class TimelineKeyReader
{
    /// <summary>Read enum keys: a string naming one declared member, or its snake_case form.</summary>
    /// <exception cref="ArgumentException">
    /// A member name reads as an asset reference (an asset id or a string containing <c>://</c>);
    /// in a property track's keys only asset references may look like one.
    /// </exception>
    public static TimelineKeyReader<TEnum> ForEnum<TEnum>()
        where TEnum : struct, Enum
    {
        foreach (string name in Enum.GetNames<TEnum>())
        {
            if (AssetId.TryParse(name, out _) || name.Contains("://", StringComparison.Ordinal))
                throw new ArgumentException(
                    $"'{typeof(TEnum)}' member '{name}' reads as an asset reference and cannot be a timeline key.",
                    nameof(TEnum)
                );
        }
        return new(
            static (entry, key) =>
            {
                string name = TimelineTomlReaders.ReadString(entry, key);
                return DataValueReader.TryParseEnum(name, out TEnum value)
                    ? value
                    : throw new FormatException(
                        $"timeline TOML: '{key}' must name a declared {typeof(TEnum).Name} member (got '{name}')"
                    );
            }
        );
    }

    /// <summary>Read asset reference keys: an asset id, or an empty string for no asset.</summary>
    public static TimelineKeyReader<AssetRef<TAsset>> ForAsset<TAsset>()
        where TAsset : Asset =>
        new(
            static (entry, key) =>
                TimelineTomlLoader.ParseAssetRef<TAsset>(TimelineTomlReaders.ReadString(entry, key), key)
        );
}
