using System.Reflection;

var assembly = Assembly.LoadFrom(args[0]);
if (assembly.GetType("GameplayCounter") is null)
    throw new Exception("The ordinary gameplay assembly did not compile its gameplay sources.");
if (assembly.GetType("ManagedCases") is not null ||
    assembly.GetType("Acacia.Testing.GeneratedTestBootstrap") is not null ||
    assembly.GetReferencedAssemblies().Any(reference => reference.Name == "Acacia.Testing"))
    throw new Exception("The ordinary gameplay assembly retained project tests or the testing SDK.");
