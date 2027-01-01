"""Exercise packaging only. Feed Maturin the existing native artifact in place of compilation."""
from pathlib import Path
import subprocess, tempfile, json, shlex, os, sys, shutil, zipfile, hashlib, csv, base64, tomllib

root=Path.cwd()
file=(root/'deploy/play/Dockerfile').read_text().replace('\\\n',' ')
builder=file.split('AS builder\n')[1].split('FROM builder AS bot')[0]
source, rest=builder.split('RUN --mount=type=cache',1)
def run(*args,**kw):
    return subprocess.run(args,check=True,**kw)

with tempfile.TemporaryDirectory() as tmp:
    tmp=Path(tmp).resolve()
    work=tmp/'build'
    work.mkdir()
    os.chdir(work)
    os.environ.pop('VIRTUAL_ENV',None)
    os.environ['UV_OFFLINE']='1'
    def copy(section):
        for line in section.splitlines():
            if not line.startswith('COPY ') or '--from=' in line: continue
            _,*srcs,dst=shlex.split(line)
            to=tmp/dst[1:] if dst.startswith('/') else work/dst
            to.mkdir(parents=True,exist_ok=True)
            for pattern in srcs:
                paths=list(root.glob(pattern))
                assert paths,pattern
                for path in paths:
                    if path.is_dir(): shutil.copytree(path,to,dirs_exist_ok=True,ignore=shutil.ignore_patterns("site"))
                    else: shutil.copy2(path,to)
    copy(source)
    assert not list(work.rglob('*.py'))
    p=work/'pyproject.toml'
    p.write_text(p.read_text().replace('manifest-path = "Cargo.toml"','manifest-path = "managym/Cargo.toml"').replace('python-source = ".."','python-source = "."'))
    Path('managym/__init__.py').touch()
    cargo=shutil.which('cargo')
    meta=json.loads(subprocess.check_output([cargo,'metadata','--manifest-path','managym/Cargo.toml','--format-version=1','--offline','--locked','--features','python']))
    print('Cargo workspace members:',len(meta['workspace_members']), flush=True)
    pkg=next(p for p in meta['packages'] if p['name']=='managym')
    target=next(t for t in pkg['targets'] if 'cdylib' in t['kind'])
    assert all(Path(t['src_path']).exists() for p in meta['packages'] if p['id'] in meta['workspace_members'] for t in p['targets'])
    artifact=tmp/'libmanagym.dylib'
    shutil.copyfile(next((root/'managym').glob('_managym.cpython-313-*.so')),artifact)
    result=dict(reason='compiler-artifact',package_id=pkg['id'],manifest_path=pkg['manifest_path'],target=target,profile=dict(opt_level='1',debuginfo=1,debug_assertions=True,overflow_checks=True,test=False),features=['python'],filenames=[str(artifact)],executable=None,fresh=True)
    wrapper=tmp/'cargo'
    wrapper.write_text(f'''#!/bin/sh
case "$1" in
  rustc) echo 'Using prebuilt native extension for packaging check' >&2
    cat <<'JSON'
{json.dumps(result)}
JSON
    ;;
  metadata|--version|-V|version) exec {cargo} "$@" ;;
  *) echo "unexpected cargo $1" >&2; exit 1 ;;
esac
''')
    wrapper.chmod(0o755)
    os.environ.update(PATH=f"{tmp}:"+os.environ["PATH"],CARGO=str(wrapper),CARGO_NET_OFFLINE='true',CARGO_BUILD_JOBS='2')
    run('uv','run','--no-project','--with','maturin==1.14.1','maturin','build','--locked','-i','python3.13','-m','managym/Cargo.toml','-o',tmp/'native')
    run('uv','run','--no-project','python','-m','zipfile','-e',next((tmp/'native').glob('*.whl')),tmp/'wheel')
    copy(rest)
    script=next(s.removeprefix("RUN ") for s in rest.splitlines() if s.startswith("RUN mkdir"))
    run('sh','-ec',script.replace('/wheel',str(tmp)+'/wheel'))
    wheel,=list((tmp/'wheels').glob('*.whl'))
    files=[*root.glob('managym/*.py'),*root.glob('managym/*.pyi'),root/'managym/arena_ids.json',root/'managym/Cargo.lock',*root.glob('managym/src/**/*.rs'),*root.glob('managym/academy/**/*.py'),*root.glob('managym/academy/**/*.json')]
    with zipfile.ZipFile(wheel) as z:
        names=set(z.namelist())
        for f in files: assert z.read(str(f.relative_to(root)))==f.read_bytes(), f
        assert not any('.pyc' in n or '/target/' in n for n in names)
        record=next(n for n in names if n.endswith('dist-info/RECORD'))
        rows=list(csv.reader(z.read(record).decode().splitlines()))
        assert {r[0] for r in rows}==names
        for f,h,size in rows:
            if f!=record:
                assert h=='sha256='+base64.urlsafe_b64encode(hashlib.sha256(z.read(f)).digest()).decode().rstrip('=')
        print('Verified source files:',len(files),'RECORD rows:',len(rows), flush=True)
    os.chdir(tmp)
    run('uv','pip','install','--python',sys.executable,'--offline','--target',tmp/'installed','--no-deps',wheel)
    shutil.copy(root/'deploy/play/asgi.py',tmp)
    (tmp/'frontend').mkdir()
    (tmp/'frontend/index.html').write_text('Academy test')
    os.environ.update(PYTHONPATH=str(tmp/'installed'),ACADEMY_MODE='hosted',ACADEMY_FRONTEND_DIR=str(tmp/'frontend'),ACADEMY_HOSTED_POLICIES='0',ACADEMY_HOSTED_POOLS='0',ACADEMY_WARMUP='0',ACADEMY_TRACES_DIR=str(tmp/'traces'),ACADEMY_CARD_ART_DIR=str(tmp/'art'),MANABOT_CACHE_DIR=str(tmp/'cache'))
    check=file.split("<<'PY'\n")[1].split('\nPY\n')[0].replace('/app/frontend',str(tmp/'frontend'))
    run(sys.executable,'-c',check+"""
assert Path(_managym.__file__).parent == Path.cwd()/'installed/managym'
from fastapi.testclient import TestClient
with TestClient(asgi.app) as client:
    assert client.get('/replay').text=='Academy test'
print('Installed extension, bot entry point and SPA routing OK')
""")
