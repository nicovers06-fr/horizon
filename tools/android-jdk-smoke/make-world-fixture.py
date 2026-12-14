"""Hand-build original private flat fixtures for real block input."""
import gzip, json, pathlib, struct, sys, uuid, hashlib, zipfile, zlib
w=pathlib.Path(sys.argv[1]); r=w/"prepared"
data_version=json.loads((r/"horizon-resources.json").read_bytes())["data_version"]
def p(fmt,*a): return struct.pack(">"+fmt,*a)
def string(s):
    v=s.encode("utf-8"); return p("H",len(v))+v
def typed(o):
    if isinstance(o,bool): return 1,p("b",o)
    if isinstance(o,int): return 3,p("i",o)
    if isinstance(o,float): return 6,p("d",o)
    if isinstance(o,str): return 8,string(o)
    if isinstance(o,dict):
        b=bytearray()
        for name,val in o.items():
            tid,payload=typed(val); b+=p("B",tid)+string(name)+payload
        return 10,bytes(b)+b"\x00"
    if isinstance(o,list):
        kids=[typed(v) for v in o]; tid=kids[0][0] if kids else 0
        assert all(t==tid for t,_ in kids)
        return 9,p("Bi",tid,len(kids))+b"".join(v for _,v in kids)
    if isinstance(o,tuple): return o
    raise TypeError(o)
def document(path, data):
    tid,obj=typed(data); path.parent.mkdir(parents=True,exist_ok=True)
    path.write_bytes(gzip.compress(p("B",tid)+string("")+obj,mtime=0))
def write_png():
    def chunk(key,b): return p("I",len(b))+key+b+p("I",zlib.crc32(key+b))
    return b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",p("IIBBBBB",16,16,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(b"".join(b"\0"+b"".join(bytes((50,155,150) if (x+y)%2 else (222,152,42)) for x in range(16)) for y in range(16))))+chunk(b"IEND",b"")
dims=json.loads((r/"data/minecraft/worldgen/world_preset/flat.json").read_bytes())["dimensions"];flat=dims["minecraft:overworld"]["generator"]["settings"]
flat["layers"]=[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:stone","height":3}]
flat["structure_overrides"]=[];flat["features"]=False;flat["lakes"]=False
iarray=lambda xs:(11,p("i",len(xs))+b"".join(p("i",x) for x in xs))
name="official-solo-fixture"
for kind in ("survival",) if "--survival" in sys.argv else ("vanilla", "modded"):
    survival = kind == "survival"
    player = "HorizonXR" if survival else "XRTester"
    u = uuid.UUID(bytes=hashlib.md5(f"OfflinePlayer:{player}".encode()).digest(), version=3)
    utag = iarray(struct.unpack(">iiii", u.bytes))
    mode = 0 if survival else 1
    if survival:
        flat["biome"] = "minecraft:plains"
        flat["layers"] = [{"block":"minecraft:bedrock","height":1},
                          {"block":"minecraft:stone","height":2},
                          {"block":"minecraft:grass_block","height":1}]
    private=w/("smoke-"+kind);private.mkdir()
    world=private/"saves"/"fixture";item = "minecraft:dirt" if survival else ("minecraft:stone" if kind=="vanilla" else "xr_fixture:amber_tile")
    document(world/"level.dat",{"Data":{"DataVersion":data_version,"Version":{"Name":"26.3","Id":data_version,"Snapshot":False,"Series":"main"},"version":19133,"LevelName":name,"GameType":mode,"initialized":True,"allowCommands":True,"singleplayer_uuid":utag,"spawn":{"pos":iarray([0,-60,-2]),"dimension":"minecraft:overworld","yaw":0.0,"pitch":0.0},"DataPacks":{"Enabled":["vanilla"],"Disabled":[]}}})
    document(world/"players"/"data"/f"{u}.dat",{"DataVersion":data_version,"UUID":utag,"Pos":[0.5,-60.0,(-2.5 if survival else -1.5)],"Dimension":"minecraft:overworld","Rotation":[0.0,0.0],"SelectedItemSlot":0,"playerGameType":mode,"Inventory":[{"Slot":(1,p("b",1 if survival else 0)),"id":item,"count":2 if survival else 64}]})
    document(world/"data/minecraft/world_gen_settings.dat",{"DataVersion":data_version,"data":{"seed":(4,p("q",42)),"generate_structures":False,"bonus_chest":False,"dimensions":dims}})
    if kind=="modded":
        (private/"horizon-mods").mkdir(); (private/"horizon-mods.txt").write_text("mod.xr_fixture:true\n")
        with zipfile.ZipFile(private/"horizon-mods"/"xr_fixture.hmod","w",zipfile.ZIP_DEFLATED) as z:
            z.writestr("horizon-mod.toml","id='xr_fixture'\nname='XR Smoke Fixture'\nversion='1'\napi='0.2'\nside='both'\ncapabilities=['registries']\n")
            entries={
                "data/xr_fixture/horizon/block/amber_tile.json":{"template":"minecraft:stone","item":True},
                "assets/xr_fixture/blockstates/amber_tile.json":{"variants":{"":{"model":"xr_fixture:block/amber_tile"}}},
                "assets/xr_fixture/models/block/amber_tile.json":{"parent":"minecraft:block/cube_all","textures":{"all":"xr_fixture:block/amber_tile"}},
                "assets/xr_fixture/items/amber_tile.json":{"model":{"type":"minecraft:model","model":"xr_fixture:block/amber_tile"}},
            }
            for path,obj in entries.items(): z.writestr(path,json.dumps(obj))
            z.writestr("assets/xr_fixture/textures/block/amber_tile.png",write_png())
facts=json.loads((r/"facts.json").read_bytes())
ids={name:facts["defaults"][name] for name in ("minecraft:air","minecraft:stone")}
print("Expected vanilla defaults:",ids)
(w/"smoke-ids.json").write_text(json.dumps(ids))
