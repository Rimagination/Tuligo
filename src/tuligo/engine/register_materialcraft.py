"""Register a locally built MaterialCraft CLI in a user-local file. No PATH changes."""
import argparse,subprocess
from pathlib import Path
from tuligo.engine.materialcraft import read,write,sha,REV,STORE,verify
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('executable',type=Path)
p.add_argument('--replace',action='store_true')
a=p.parse_args()
exe=a.executable.resolve(strict=True)
meta=Path.home()/'.cache'/'aec-studio'/'materialcraft.json'
version=subprocess.check_output([exe,'--version'],text=True).strip()
if '0.5.1' not in version:raise RuntimeError('Expected MaterialCraft CLI 0.5.1')
verify(STORE/'sbs')
data=dict(executable=str(exe),version=version,sha256=sha(exe),expected_commit=REV)
if meta.exists() and not a.replace and read(meta)!=data:raise FileExistsError(meta)
write(meta,data)
print(meta,version)
