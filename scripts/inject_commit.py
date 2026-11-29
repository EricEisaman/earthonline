import subprocess
import pathlib

msg = subprocess.check_output(["git", "log", "-1", "--format=%s"], text=True).strip()
safe = msg.replace("\\", "\\\\").replace('"', '\\"').replace("\n", " ")
line = f'console.log("[commit] {safe}");\n'

for path in pathlib.Path(".").rglob("eo_web.js"):
    text = path.read_text()
    if "__COMMIT_MSG__" in text:
        text = text.replace("__COMMIT_MSG__", safe)
    elif "[commit]" not in text:
        text = line + text
    path.write_text(text)
    print(f"injected into {path}: {msg}")
