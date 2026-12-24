// The program is a thin caller: every module is in the library, so the code and its tests are compiled once, not once
// for the library and once for the binary (ADR-0061).

fn main() {
    ai_architect_mcp::server::main();
}
