import sys, subprocess, tempfile
from pathlib import Path
from scripts.build_managym_extension import maturin_command,install_extension_from_wheel
root=Path.cwd()
with tempfile.TemporaryDirectory(dir=root/'.lf/scratch') as d:
    cmd=maturin_command(root,d)
    cmd.remove('--release')
    subprocess.run(cmd,cwd=root/'managym',check=True)
    install_extension_from_wheel(root,Path(d))
