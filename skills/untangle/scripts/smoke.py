"""Exercise both upstream tools in a disposable Git repository."""
import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from workflow import understand

runner = [sys.executable, "-I", str(Path(__file__).with_name("workflow.py").resolve())]
with TemporaryDirectory() as directory:
    root = Path(directory)

    def run(*args):
        return subprocess.check_output(args, cwd=root, encoding="utf-8")

    run("git", "init", "-q")
    run(*runner, "check")
    assert "Hidden links" in run(*runner, "caldo")
    assert "knowledge-graph.json" in run(*runner, "understand")
    source = root / "example.py"
    source.write_text("def greet(): return 'hello'\n", encoding="utf-8")
    run("git", "add", "example.py")
    run("node", understand.with_name("scan-project.mjs"), root, root / "scan.json")
    assert "example.py" in (root / "scan.json").read_text(encoding="utf-8")
    (root / "hello.sh").write_text("hello() { echo hello; }\n", encoding="utf-8")
    (root / "main.tf").write_text('variable "message" {}\n', encoding="utf-8")
    batch = [{"path": path, "language": lang, "sizeLines": 1, "fileCategory": "code"}
             for path, lang in [("example.py", "python"), ("hello.sh", "bash"), ("main.tf", "hcl")]]
    (root / "input.json").write_text(json.dumps({
        "projectRoot": directory, "batchFiles": batch, "batchImportData": {}
    }), encoding="utf-8")
    run("node", understand.with_name("extract-structure.mjs"), root / "input.json", root / "out.json")
    result = json.loads((root / "out.json").read_text(encoding="utf-8"))
    assert result["filesAnalyzed"] == 3 and not result["failures"], result
    (root / ".ua").mkdir(exist_ok=True)
    # Fixture stands in for the agent's semantic analysis.
    (root / ".ua/knowledge-graph.json").write_text(json.dumps({
        "nodes": [{"id": "file:example.py", "type": "file", "name": "example.py"}], "edges": []
    }), encoding="utf-8")
    run(*runner, "map")
    assert "greet" in run(*runner, "query", "greet")
    source.write_text("def welcome_user(): return 'welcome'\n", encoding="utf-8")
    run(*runner, "map")
    assert "welcome_user" in run(*runner, "query", "welcome_user")
    print("Scan, initial index, incremental sync and symbol lookups passed.")
