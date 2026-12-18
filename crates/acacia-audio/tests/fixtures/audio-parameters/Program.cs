using System.Globalization;
using Acacia.Engine;
using Acacia.Engine.Audio;

foreach (var type in typeof(AudioEffectKind).Assembly.GetTypes()
    .Where(type => type.IsEnum)
    .OrderBy(type => type.Name, StringComparer.Ordinal))
{
    Console.WriteLine($"[{type.Name}]");
    foreach (var name in Enum.GetNames(type))
    {
        var value = Convert.ToUInt32(Enum.Parse(type, name), CultureInfo.InvariantCulture);
        Console.WriteLine($"{name} = {value}");
    }
}
