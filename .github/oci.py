#!/usr/bin/env python3
"""Build, start and publish OCI images on this machine with containerd and BuildKit, without Docker.

  oci.py setup                              make the small virtual machine that has both, once (Lima, about 2 GB)
  oci.py status                             whether it is there
  oci.py build FOLDER FILE NAME [--platform LIST] [--containerfile F] [--about KEY=VALUE ...] [--cache-dir DIR]
                                            build an OCI image of FOLDER into FILE, and print its digest
  oci.py load FILE                          make it known to containerd, to start it
  oci.py run ARGS ...                       the same as `docker run ARGS`, done by nerdctl
  oci.py push FILE NAME                     publish it with the login of gh; the digest stays the same
  oci.py stop                               stop the virtual machine

Containers need Linux, so on a Mac this works in a virtual machine of Lima named `oci`. It starts by itself, sees no
folder of the Mac, and stops after a release. On Linux, nerdctl and buildctl of the machine itself are used.
make_release.py uses this file. It belongs to base-template; change it there (docs/templates.md).
Exit code: that of the command, or 2 when it could not run.
"""

import argparse
import base64
import hashlib
import json
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import uuid
from pathlib import Path

VM = "oci"
MAC = platform.system() == "Darwin"


class CannotRun(Exception):
    pass


def state():
    """Running, Stopped, or None when there is no virtual machine."""
    if not shutil.which("limactl"):
        raise CannotRun("Lima is not installed: brew install lima")
    got = subprocess.run(["limactl", "list", "--format", "{{.Name}} {{.Status}}"], capture_output=True, text=True)
    return dict(x.split() for x in got.stdout.splitlines() if len(x.split()) == 2).get(VM)


def setup():
    if not MAC:
        missing = [x for x in ("nerdctl", "buildctl") if not shutil.which(x)]
        if missing:
            raise CannotRun(f"install {' and '.join(missing)}: https://github.com/containerd/nerdctl")
        return
    if state() is None:
        subprocess.run(["limactl", "create", f"--name={VM}", "--tty=false", "--cpus=4", "--memory=4", "--disk=20", "--mount-none",
                        "--containerd=user", "template:default"], check=True)
    start()


def start():
    """Start the virtual machine when it is stopped. Returns whether this call did."""
    if not MAC or (now := state()) == "Running":
        return False
    if now is None:
        raise CannotRun("there is no virtual machine for images yet: python3 .github/oci.py setup")
    got = subprocess.run(["limactl", "start", "--tty=false", VM], capture_output=True, text=True)
    if got.returncode:
        raise CannotRun(f"the virtual machine did not start: {got.stderr.strip()[-400:]}")
    return True


def stop():
    if MAC and state() == "Running":
        subprocess.run(["limactl", "stop", "--tty=false", VM], capture_output=True, check=True)


def inside(*args, **more):
    """Run a command where containerd is."""
    return subprocess.run([*(["limactl", "shell", "--workdir=/", VM] if MAC else []), *args], **more)


def must(*args, **more):
    got = inside(*args, stdout=more.pop("stdout", subprocess.PIPE), stderr=subprocess.PIPE, **more)
    if got.returncode:
        raise CannotRun(f"{args[0]}: {got.stderr.decode(errors='replace').strip()[-1500:]}")
    return got.stdout


def digest(file):
    """The digest of the image in an OCI archive: that of the list of platforms, which is what a registry shows."""
    with tarfile.open(file) as archive:
        index = json.load(archive.extractfile("index.json"))
        if len(index["manifests"]) != 1:
            raise CannotRun(f"{file} has {len(index['manifests'])} images, and not one")
        found = index["manifests"][0]["digest"]
        content = archive.extractfile("blobs/" + found.replace(":", "/")).read()
    if "sha256:" + hashlib.sha256(content).hexdigest() != found:
        raise CannotRun(f"{file} is damaged")
    return found


def outputs(name, about):
    """The options of BuildKit for what is said about an image: as labels, and on the list and on each image in it."""
    labels, notes = [], [f"name={name}"]
    for pair in about:
        key, value = pair.split("=", 1)
        labels += ["--opt", f"label:org.opencontainers.image.{key}={value}"]
        text = value.replace('"', "'")
        notes += [f'"annotation{part}.org.opencontainers.image.{key}={text}"' for part in ("", "-index")]
    return labels, ",".join(["type=oci", *notes])


# BuildKit without root listens in the folder of the user. nerdctl finds it by itself, and buildctl does not.
SOCKET = 'for s in "$XDG_RUNTIME_DIR"/buildkit-default "$XDG_RUNTIME_DIR"/buildkit /run/buildkit-default /run/buildkit; do ' \
         '[ -S "$s/buildkitd.sock" ] && export BUILDKIT_HOST="unix://$s/buildkitd.sock" && break; done; exec '


def cache_options(cache_dir, help_text, found):
    """The options of buildctl that keep the build cache in a folder. None when this BuildKit has no such options.
    `found` says whether the folder already holds a cache: there is nothing to import from an empty one."""
    if not cache_dir or "--export-cache" not in help_text or "--import-cache" not in help_text:
        return []
    options = ["--export-cache", f"type=local,dest={cache_dir},mode=max"]
    return ["--import-cache", f"type=local,src={cache_dir}", *options] if found else options


def cached(progress):
    """How many steps of a Containerfile came from the cache, and how many there were, in the plain progress of BuildKit."""
    steps = set(re.findall(r"^(#\d+) \[[^\]]*\d+/\d+\]", progress, re.M))
    return len(steps & set(re.findall(r"^(#\d+) CACHED$", progress, re.M))), len(steps)


def build(folder, file, name, platforms, containerfile, about, cache_dir=None):
    if cache_dir and not cache_dir.startswith("/"):
        raise CannotRun("--cache-dir has to be a full path, where BuildKit runs")
    start()
    work = f"/tmp/oci-{uuid.uuid4().hex[:8]}"
    labels, output = outputs(name, about)
    try:
        pack = subprocess.Popen(["tar", "--no-xattrs", "-C", str(folder), "-cf", "-", "."], stdout=subprocess.PIPE, env={"COPYFILE_DISABLE": "1", "PATH": "/usr/bin:/bin"})
        must("sh", "-c", f"mkdir -p {work}/context {work}/file && tar -xf - -C {work}/context", stdin=pack.stdout)
        if pack.wait():
            raise CannotRun(f"could not read {folder}")
        must("sh", "-c", f"cat > {work}/file/Containerfile", input=Path(containerfile).read_bytes())
        command = ["buildctl", "build", "--frontend", "dockerfile.v0", "--local", f"context={work}/context", "--local", f"dockerfile={work}/file",
                   "--opt", "filename=Containerfile", "--opt", f"platform={platforms}", "--opt", "image-resolve-mode=pull", *labels, "--output", output]
        if cache_dir:
            help_text = inside("buildctl", "build", "--help", capture_output=True, text=True).stdout
            found = inside("test", "-f", f"{cache_dir}/index.json").returncode == 0
            options = cache_options(cache_dir, help_text, found)
            if not options:
                print("this BuildKit cannot keep a cache in a folder: building without", file=sys.stderr)
            command += ["--progress", "plain", *options]
        with Path(file).open("wb") as to:
            got = inside("sh", "-c", SOCKET + shlex.join(command), stdout=to, stderr=subprocess.PIPE)
        progress = got.stderr.decode(errors="replace")
        if got.returncode:
            raise CannotRun(f"buildctl: {progress.strip()[-1500:]}")
        if cache_dir:
            print("cache: {} of {} build steps were cached".format(*cached(progress)), file=sys.stderr)
    finally:
        inside("rm", "-rf", work, capture_output=True)
    return digest(file)


def load(file):
    """Make an image known to containerd, for the processor of this machine, under the name it was built with."""
    start()
    with Path(file).open("rb") as data:
        must("nerdctl", "load", stdin=data)


def may_push(token):
    """Whether a login of gh can publish an image. A token that does not tell its rights, such as a fine-grained one, may."""
    ask = urllib.request.Request("https://api.github.com/user", headers={"Authorization": f"Bearer {token}"})
    with urllib.request.urlopen(ask, timeout=20) as answer:
        scopes = answer.headers.get("X-OAuth-Scopes")
    return scopes is None or "write:packages" in scopes


def published(name, user, token):
    """The digest that the registry has for an image."""
    registry, rest = name.split("/", 1)
    repository, tag = rest.rsplit(":", 1)
    basic = base64.b64encode(f"{user}:{token}".encode()).decode()
    ask = urllib.request.Request(f"https://{registry}/token?service={registry}&scope=repository:{repository}:pull", headers={"Authorization": f"Basic {basic}"})
    with urllib.request.urlopen(ask, timeout=20) as answer:
        bearer = json.load(answer)["token"]
    ask = urllib.request.Request(f"https://{registry}/v2/{repository}/manifests/{tag}", method="HEAD", headers={
        "Authorization": f"Bearer {bearer}", "Accept": "application/vnd.oci.image.index.v1+json"})
    with urllib.request.urlopen(ask, timeout=20) as answer:
        return answer.headers["Docker-Content-Digest"]


def push(file, name, user, token):
    """Publish an image as it is, for every platform, and look that the registry has the same digest."""
    start()
    registry = name.split("/")[0]
    with Path(file).open("rb") as data:
        must("nerdctl", "load", "--all-platforms", stdin=data)
    must("nerdctl", "login", "--username", user, "--password-stdin", registry, input=token.encode())
    try:
        must("nerdctl", "push", "--quiet", "--all-platforms", name)
    finally:
        inside("nerdctl", "logout", registry, capture_output=True)
    if (there := published(name, user, token)) != digest(file):
        raise CannotRun(f"{name} is {there} in the registry, and was built as {digest(file)}")


def self_test():
    labels, output = outputs("ghcr.io/o/r:1.0.0", ["title=x", 'description=a, "b"'])
    cases = [
        ("a label", labels[:2], ["--opt", "label:org.opencontainers.image.title=x"]),
        ("the notes are on the list and on the images", output.count("image.title=x"), 2),
        ("a comma and quotes do not break the options", "\"annotation.org.opencontainers.image.description=a, 'b'\"" in output, True),
    ]
    both = "--import-cache --export-cache"
    progress = "#1 [internal] load\n#1 CACHED\n#2 [linux/arm64 1/2] FROM x\n#2 CACHED\n#3 [2/2] COPY a b\n#3 DONE 0.1s\n"
    cases += [
        ("no cache options without a folder", cache_options(None, both, True), []),
        ("an empty folder is only written", cache_options("/c", both, False), ["--export-cache", "type=local,dest=/c,mode=max"]),
        ("a cache is read and written", cache_options("/c", both, True),
         ["--import-cache", "type=local,src=/c", "--export-cache", "type=local,dest=/c,mode=max"]),
        ("a BuildKit without caches builds plainly", cache_options("/c", "--no-cache", True), []),
        ("cached steps are counted, and not the internal ones", cached(progress), (1, 2)),
    ]
    failed = [(n, got) for n, got, want in cases if got != want]
    for name, got in failed:
        print(f"FAIL {name}: {got}")
    print(f"{len(cases) - len(failed)} of {len(cases)} passed")
    return not failed


def login():
    """The user and the token of gh for publishing by hand."""
    user = subprocess.run(["gh", "api", "user", "--jq", ".login"], capture_output=True, text=True).stdout.strip()
    token = subprocess.run(["gh", "auth", "token"], capture_output=True, text=True).stdout.strip()
    if not (user and token):
        raise CannotRun("gh has no login: gh auth login")
    return user, token


def main():
    if sys.argv[1:2] == ["run"]:  # everything after it belongs to nerdctl
        start()
        return inside("nerdctl", "run", *sys.argv[2:], stdin=subprocess.DEVNULL).returncode
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--self-test", action="store_true")
    sub = p.add_subparsers(dest="command")
    for name in ("setup", "status", "stop"):
        sub.add_parser(name)
    b = sub.add_parser("build")
    b.add_argument("folder")
    b.add_argument("file")
    b.add_argument("name")
    b.add_argument("--platform", default="linux/amd64,linux/arm64")
    b.add_argument("--containerfile", default="Containerfile")
    b.add_argument("--about", action="append", default=[], metavar="KEY=VALUE")
    b.add_argument("--cache-dir", help="keep the build cache in this folder, where BuildKit runs: in the VM on a Mac")
    sub.add_parser("load").add_argument("file")
    s = sub.add_parser("push")
    s.add_argument("file")
    s.add_argument("name")
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    if a.command == "setup":
        setup()
        print("ready")
    elif a.command == "status":
        print({None: "not made yet: oci.py setup"}.get(now := state(), now) if MAC else "this machine itself")
    elif a.command == "stop":
        stop()
    elif a.command == "build":
        print(build(a.folder, a.file, a.name, a.platform, a.containerfile, a.about, a.cache_dir))
    elif a.command == "load":
        load(a.file)
    elif a.command == "push":
        push(a.file, a.name, *login())
        print(f"{a.name}@{digest(a.file)}")
    else:
        p.print_help()
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CannotRun, OSError, subprocess.CalledProcessError) as error:
        print(f"could not run: {error}", file=sys.stderr)
        sys.exit(2)
