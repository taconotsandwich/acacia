using System.Text;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    private static void WriteArtifactsTransaction(
        ShippedMetadataArtifacts artifacts,
        string rustDirectory,
        string binaryDirectory
    )
    {
        var outputs = new[]
        {
            new ArtifactOutput(
                Path.Combine(rustDirectory, "script_fields.rs"),
                Encoding.UTF8.GetBytes(artifacts.ScriptFields)
            ),
            new ArtifactOutput(Path.Combine(binaryDirectory, "field_map.bin"), artifacts.FieldMap),
            new ArtifactOutput(
                Path.Combine(binaryDirectory, "behavior_manifest.json"),
                Encoding.UTF8.GetBytes(artifacts.BehaviorManifest)
            ),
            new ArtifactOutput(
                Path.Combine(binaryDirectory, "data_manifest.json"),
                Encoding.UTF8.GetBytes(artifacts.DataManifest)
            ),
            new ArtifactOutput(
                Path.Combine(binaryDirectory, "descriptor_manifest.json"),
                Encoding.UTF8.GetBytes(artifacts.DescriptorManifest)
            ),
            new ArtifactOutput(
                Path.Combine(binaryDirectory, "behavior_task_manifest.json"),
                Encoding.UTF8.GetBytes(artifacts.BehaviorTaskManifest)
            ),
            new ArtifactOutput(
                Path.Combine(binaryDirectory, "zone_schema_manifest.json"),
                Encoding.UTF8.GetBytes(artifacts.ZoneSchemaManifest)
            ),
        };
        if (outputs.Select(output => output.Path).Distinct(StringComparer.Ordinal).Count() != outputs.Length)
        {
            throw new WeaverException("shipped metadata output paths are not distinct.");
        }

        try
        {
            foreach (
                string directory in outputs
                    .Select(output => Path.GetDirectoryName(output.Path)!)
                    .Distinct(StringComparer.Ordinal)
            )
            {
                Directory.CreateDirectory(directory);
            }
            foreach (ArtifactOutput output in outputs)
            {
                if (Directory.Exists(output.Path))
                {
                    throw new WeaverException($"shipped metadata output path is a directory: {output.Path}");
                }
                output.Changed =
                    !File.Exists(output.Path) || !File.ReadAllBytes(output.Path).AsSpan().SequenceEqual(output.Content);
            }
            ArtifactOutput[] changed = outputs.Where(output => output.Changed).ToArray();
            if (changed.Length == 0)
                return;

            foreach (ArtifactOutput output in changed)
            {
                output.TemporaryPath = output.Path + ".tmp-" + Guid.NewGuid().ToString("N");
                File.WriteAllBytes(output.TemporaryPath, output.Content);
                if (File.Exists(output.Path))
                {
                    output.BackupPath = output.Path + ".bak-" + Guid.NewGuid().ToString("N");
                    File.Copy(output.Path, output.BackupPath);
                }
            }

            try
            {
                foreach (ArtifactOutput output in changed)
                {
                    File.Move(output.TemporaryPath!, output.Path, overwrite: true);
                    output.Applied = true;
                }
            }
            catch (Exception commitError)
            {
                Exception? rollbackError = RollBack(changed);
                if (rollbackError is not null)
                {
                    foreach (ArtifactOutput output in changed)
                        output.PreserveBackup = true;
                    throw new WeaverException(
                        $"shipped metadata transaction failed and rollback also failed: "
                            + $"{commitError.Message}; rollback: {rollbackError.Message}",
                        rollbackError
                    );
                }
                throw;
            }
        }
        catch (WeaverException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new WeaverException($"shipped metadata transaction failed: {error.Message}", error);
        }
        finally
        {
            foreach (ArtifactOutput output in outputs)
            {
                DeleteIfPresent(output.TemporaryPath);
                if (!output.PreserveBackup)
                    DeleteIfPresent(output.BackupPath);
            }
        }
    }

    private static Exception? RollBack(IEnumerable<ArtifactOutput> outputs)
    {
        Exception? failure = null;
        foreach (ArtifactOutput output in outputs.Where(output => output.Applied).Reverse())
        {
            try
            {
                if (output.BackupPath is not null)
                    File.Move(output.BackupPath, output.Path, overwrite: true);
                else
                    File.Delete(output.Path);
                output.Applied = false;
            }
            catch (Exception error)
            {
                failure ??= error;
            }
        }
        return failure;
    }

    private static void DeleteIfPresent(string? path)
    {
        if (path is not null && File.Exists(path))
            File.Delete(path);
    }

    private sealed class ArtifactOutput
    {
        internal ArtifactOutput(string path, byte[] content)
        {
            Path = path;
            Content = content;
        }

        internal string Path { get; }
        internal byte[] Content { get; }
        internal bool Changed { get; set; }
        internal bool Applied { get; set; }
        internal bool PreserveBackup { get; set; }
        internal string? TemporaryPath { get; set; }
        internal string? BackupPath { get; set; }
    }
}
