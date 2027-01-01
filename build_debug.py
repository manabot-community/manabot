import os, subprocess, sys
from pathlib import Path
from tempfile import TemporaryDirectory
sys.path.insert(0, "scripts")
import build_managym_extension as b
root = Path.cwd()
(root/".cache").mkdir(exist_ok=True)
env = {**os.environ, "CARGO_BUILD_JOBS": "2"}
with TemporaryDirectory(dir=root/".cache", prefix="managym-extension-") as d:
    cmd = [c for c in b.maturin_command(root, d, maturin=str(root/".venv/bin/maturin")) if c != "--release"]
    subprocess.run(cmd, cwd=root/"managym", env=env, check=True)
    b.install_extension_from_wheel(root, Path(d))
