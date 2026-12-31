// Synthetic corpus file: the entry. It wires the others.
using Shop.Storage;

namespace Shop;

public class App
{
    private readonly ConsoleLogger _logger = new("app");
    private readonly MemoryStore<string> _store;

    public string Name { get; set; }

    public App()
    {
        _store = new MemoryStore<string>(_logger);
    }

    public void Run()
    {
        _store.Set("hello", "world");
        _store.Copy("hello", "bye");
        _logger.Log(_store.Get("bye"));
        _logger.Log("done", _store.Count);
    }
}

public static class Program
{
    public static void Main()
    {
        var app = new App();
        app.Run();
    }
}
