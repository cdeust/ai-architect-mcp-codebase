// language_provider::csharp — the resolution conventions of C# (ADR-0069).
//
// The calls, bases and usings of C# are resolved by `resolver::csharp`, with the
// namespaces of the repository. What stands here serves the passes that every
// language shares.

use super::LanguageProvider;

pub struct CsharpProvider;

impl LanguageProvider for CsharpProvider {
    fn language(&self) -> &'static str {
        "csharp"
    }
    fn import_separator(&self) -> &'static str {
        "." // `using System.Text;`
    }
    fn external_prefixes(&self) -> &'static [&'static str] {
        // source: learn.microsoft.com/dotnet/api, the root namespaces of the
        // base class library and of the packages Microsoft publishes.
        &["System", "Microsoft", "Windows"]
    }
    fn primitives(&self) -> &'static [&'static str] {
        // The keywords (`int`, `string`) are lowercase (auto-skipped); these are
        // the names of the same types in the base class library.
        // source: ECMA-334 §8.3.5 (simple types) and §8.2 (reference types).
        &[
            "Boolean", "Byte", "SByte", "Char", "Decimal", "Double", "Single", "Int32", "UInt32",
            "Int64", "UInt64", "Int16", "UInt16", "IntPtr", "UIntPtr", "Object", "String", "Void",
        ]
    }
}
