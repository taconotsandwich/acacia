namespace Acacia.Engine.Persistence;

public abstract class SaveMigration
{
    public abstract int FromVersion { get; }
    public abstract int ToVersion { get; }
    public abstract void Migrate(SaveMigrationContext context);
}
