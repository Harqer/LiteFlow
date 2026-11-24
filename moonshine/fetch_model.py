"""Download only the native SDK's exact model revision; share its user cache."""
import base64
import json
import os
import pathlib
import struct
import subprocess
import sys
from urllib.parse import urlsplit

manifest=json.loads(pathlib.Path(sys.argv[1]).read_text())
groups=manifest.get("groups",[])
cache=pathlib.Path(os.environ.get("MOONSHINE_VOICE_CACHE") or
                   pathlib.Path(os.environ.get("XDG_CACHE_HOME") or
                                pathlib.Path.home()/".cache")/"moonshine_voice")
def safe_url(url):
    u=urlsplit(url)
    parts=pathlib.PurePosixPath(u.path.lstrip("/")).parts
    if u.scheme!="https" or u.netloc!="download.moonshine.ai" or ".." in parts or not parts:
        raise ValueError(f"Unexpected model URL: {url}")
    return u,parts
def directory(url):
    u,parts=safe_url(url)
    return cache/u.netloc/pathlib.Path(*parts)

# Castagnoli CRC, as specified in the official model manifest.
table=[]
for n in range(256):
    for _ in range(8):
        n=(n>>1)^ (0x82F63B78 if n&1 else 0)
    table.append(n)
def matches(path, item):
    if not path.is_file():
        return False
    size=item.get("size")
    if size is not None and path.stat().st_size!=int(size):
        return False
    checksum=item.get("checksum")
    if not checksum:
        return True
    if str(item.get("checksum_type","crc32c")).lower()!="crc32c":
        raise ValueError("Unsupported checksum type")
    crc=0xffffffff
    with path.open("rb") as f:
        while block:=f.read(1024*1024):
            for b in block:
                crc=table[(crc^b)&255]^(crc>>8)
    value=crc^0xffffffff
    return checksum in (base64.b64encode(struct.pack(">I",value)).decode(),
                        f"{value:08x}",f"{value:08X}")

main=None
for group in groups:
    folder=directory(group["base_url"])
    files=group["files"]
    names={item["name"] for item in files}
    if "encoder.ort" in names or "encoder_model.ort" in names:
        if main is not None and main!=folder:
            raise ValueError("Ambiguous model directories in manifest")
        main=folder
    folder.mkdir(parents=True,exist_ok=True)
    for item in files:
        name=item["name"]
        if pathlib.PurePosixPath(name).name!=name or name in (".","..",""):
            raise ValueError("Unexpected model filename")
        target=folder/name
        url=item["url"]
        safe_url(url)
        if matches(target,item):
            continue
        # Never mix revisions. Only reuse an identical file after the
        # manifest's checksum and size have both been verified.
        reused=False
        if item.get("checksum") and item.get("size") is not None:
            for prior in folder.parent.glob("*/"+name):
                if prior!=target and matches(prior,item):
                    temp=target.with_name(name+".reuse")
                    try:
                        temp.unlink(missing_ok=True)
                        os.link(prior,temp)
                        os.replace(temp,target)
                        reused=True
                        break
                    except OSError:
                        temp.unlink(missing_ok=True)
        if reused:
            continue
        part=target.with_name(name+".part")
        print(f"Fetching {name}",file=sys.stderr)
        try:
            subprocess.run(["curl","-fL","--retry","2","--connect-timeout","20",
                            url,"-o",str(part)],check=True)
            if not matches(part,item):
                raise ValueError(f"Model integrity check failed: {name}")
            os.replace(part,target)
        finally:
            part.unlink(missing_ok=True)
if main is None:
    raise ValueError("Native manifest did not contain a speech encoder")
print(main.resolve())
