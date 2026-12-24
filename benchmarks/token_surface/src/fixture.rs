//! The fixture repo that the workload runs against, generated in-code.

use std::path::Path;

/// Generates a deterministic fixture: `core.py` defines `core_process` and
/// `Config`; a dozen module files call `core_process` and reference `Config`, so
/// resolution yields caller edges and search has 'process'/'config' hits. Kept
/// small so the whole benchmark runs in a couple of seconds.
pub(crate) fn write_fixture(repo: &Path) {
    std::fs::create_dir_all(repo).expect("mk repo");
    std::fs::write(
        repo.join("core.py"),
        "def core_process(x):\n    return x + 1\n\n\
         class Config:\n    def __init__(self):\n        self.retries = 3\n\n\
         def load_config():\n    return Config()\n",
    )
    .expect("core");
    std::fs::write(
        repo.join("main.py"),
        "from core import core_process, load_config\n\n\
         def main():\n    cfg = load_config()\n    return core_process(cfg.retries)\n",
    )
    .expect("main");
    for i in 0..40 {
        std::fs::write(
            repo.join(format!("mod{i:02}.py")),
            format!(
                "from core import core_process\n\n\
                 def process_item{i}(v):\n    return core_process(v) + {i}\n\n\
                 def config_helper{i}():\n    return {i}\n\n\
                 class Widget{i}:\n    def run(self):\n        return process_item{i}({i})\n"
            ),
        )
        .expect("mod");
    }
}
