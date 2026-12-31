// Synthetic corpus file: the other part of the type, with one method in each branch of a condition.
namespace Shop.Storage
{
    public partial class MemoryStore<T>
    {
        private void Trace(string what, string key)
        {
            _logger.Log(Format(what, key));
        }

#if VERBOSE
        private static string Format(string what, string key) => "store: " + what + " " + key;
#else
        private static string Plain(string text) => text.Trim();

        private static string Format(string what, string key) => Plain(what + " " + key);
#endif
    }
}
