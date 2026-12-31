// Synthetic corpus file: an interface, an abstract class, an override and overloads.
using System;

namespace Shop.Logging;

public interface ILogger
{
    void Log(string message);
}

public abstract class Logger : ILogger
{
    public void Log(string message) => Write("info", message);

    public void Log(string message, int count)
    {
        Write("info", message + " x" + count);
    }

    protected abstract void Write(string level, string message);
}

public class ConsoleLogger : Logger
{
    private readonly string _prefix;

    public ConsoleLogger(string prefix)
    {
        _prefix = prefix;
    }

    protected override void Write(string level, string message)
    {
        Console.WriteLine(_prefix + " [" + level + "] " + message);
    }
}

public sealed class NullLogger : ILogger
{
    public void Log(string message) { }
}
