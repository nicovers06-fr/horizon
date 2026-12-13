"""Fetch the version-pinned core inputs to a disposable development directory.

Never upload the inputs or generated resources. This is not a player downloader
or a substitute for the launcher's ownership check.
"""
import concurrent.futures,hashlib,json,pathlib,subprocess,sys,urllib.parse
w=pathlib.Path(sys.argv[1]); lock=json.load(open("research-lock.json"))["minecraft"]; mc=w/"minecraft"; version=mc/"versions/26.3"; version.mkdir(exist_ok=True,parents=True)
base="https://piston-meta.mojang.com/v1/packages/a49f7d618fe9028d0a983d6dc24c8194b0e5dfb7/26.3.json"
def fetch(url,p,sha=None,size=None,alg="sha1"):
    assert urllib.parse.urlsplit(url).scheme=="https"
    p.parent.mkdir(parents=True,exist_ok=True)
    def good(path):
        if not path.is_file() or size is not None and path.stat().st_size!=size:return False
        with path.open("rb") as f:return sha is None or hashlib.file_digest(f,alg).hexdigest()==sha
    if good(p): return
    q=p.with_suffix(p.suffix+".part")
    subprocess.run(["curl","-fSs","--proto","=https","--retry","2","--max-time","150",url,"-o",str(q)],check=True)
    if not good(q):raise RuntimeError(f"checksum/size mismatch: {p.name}")
    q.rename(p)
v=version/"26.3.json"
sha="a49f7d618fe9028d0a983d6dc24c8194b0e5dfb7"; assert sha in lock["accepted_manifest_sha1"]
fetch(base,v,sha); m=json.loads(v.read_bytes()); a=m["assetIndex"]; assert a["sha1"] in lock["accepted_asset_index_sha1"]
assets=mc/"assets"; index=assets/"indexes"/"34.json"; assert a["id"]=="34"
jobs=[]
for k,p in [("client",version/"26.3.jar"),("server",w/"server.jar")]:
    d=m["downloads"][k]; assert d["sha1"]==lock[k+"_sha1"]; jobs.append((d,p))
jobs.append((a,index))
libs={}
for lib in m["libraries"]:
    d=lib.get("downloads",{}).get("artifact")
    if d:libs[d["path"]]=d
for rel,d in libs.items():
    p=pathlib.PurePosixPath(rel); assert not p.is_absolute() and ".." not in p.parts
    jobs.append((d,mc/"libraries"/p))
def get(entry):
    d,p=entry
    assert urllib.parse.urlsplit(d["url"]).hostname in {"piston-data.mojang.com","piston-meta.mojang.com","libraries.minecraft.net"}
    fetch(d["url"],p,d["sha1"],d["size"])
with concurrent.futures.ThreadPoolExecutor(max_workers=10) as pool:list(pool.map(get,jobs))
print("Verified",len(jobs),"Mojang inputs.",flush=True)

