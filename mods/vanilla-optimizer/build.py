"""Rebuild the two embedded startup agents. No Minecraft download is required."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import urllib.request
import zipfile

BASE = Path(__file__).resolve().parent
OUTPUT = BASE.parents[1] / "crates/chelauncher-minecraft/optimizer"
LWJGL = "lwjgl-unsafe-agent-2.0.jar"
ASM_VERSION = "9.10.1"
PINS = {
    "asm.jar": "ed825d10ab1399c8c0cb669e688cf0c8c82629b4c8399b58352b68e92ca10fcb",
    "asm-tree.jar": "3dfb0d5b6a106cd40b5b250e39935fbf2f927f4477546a5369a3ac609cf0506b",
    "asm-analysis.jar": "dede75a21306b65974ecd8f87114ff6970f09fb794157a4ca09ab25c888c2bfc",
    LWJGL: "6c07d3508dc090a12076876bdc227a19ce195a41c9e2c6535c3f82213b1b2015",
}


def fetch(name, cache, root):
    if cache:
        data = (cache / name).read_bytes()
    else:
        lib = name[:-4]
        path = (f"org/glavo/lwjgl-unsafe-agent/2.0/{LWJGL}" if name == LWJGL else
                f"org/ow2/asm/{lib}/{ASM_VERSION}/{lib}-{ASM_VERSION}.jar")
        with urllib.request.urlopen("https://repo.maven.apache.org/maven2/" + path, timeout=30) as resp:
            data = resp.read()
    if hashlib.sha256(data).hexdigest() != PINS[name]:
        raise ValueError(f"{name} SHA-256 mismatch")
    dest = root / name
    dest.write_bytes(data)
    return dest


def package(classes, libraries):
    # Equal length prefixes preserve the modified UTF-8 constant lengths.
    source, target = "org/objectweb/asm", "dev/chelaunch/asm"
    assert len(source) == len(target)
    files = {
        "META-INF/MANIFEST.MF": (
            b"Manifest-Version: 1.0\r\nPremain-Class: dev.chelauncher.vanilla.Optimizer\r\n\r\n"
        ),
        "META-INF/ASM-LICENSE.txt": (BASE / "ASM-LICENSE.txt").read_text(encoding="utf-8").encode(),
        "dev/chelauncher/vanilla/profiles.txt": (BASE / "profiles.txt").read_text(encoding="ascii").encode(),
    }
    for path in classes.rglob("*.class"):
        files[path.relative_to(classes).as_posix()] = path.read_bytes()
    for lib in libraries:
        with zipfile.ZipFile(lib) as jar:
            for name in jar.namelist():
                if name.startswith(source + "/") and name.endswith(".class"):
                    files[name.replace(source, target)] = jar.read(name)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as jar:
        for name, data in sorted(files.items()):
            data = data.replace(source.encode(), target.encode())
            data = data.replace(source.replace("/", ".").encode(), target.replace("/", ".").encode())
            info = zipfile.ZipInfo(name)
            info.create_system = 0  # Identical ZIP metadata on Windows and Unix.
            jar.writestr(info, data, zipfile.ZIP_DEFLATED, compresslevel=9)
    return out.getvalue()


def run(root, args):
    java = lambda cmd: str(args.jdk / "bin" / cmd) if args.jdk else cmd
    libs = [fetch(dep, args.deps, root) for dep in ["asm.jar", "asm-tree.jar"]]
    lwjgl = fetch(LWJGL, args.deps, root)
    classes = root / "main"
    cp = os.pathsep.join(map(str, libs))
    subprocess.run([java("javac"), "--release", "8", "-Xlint:-options", "-g:none", "-encoding", "UTF-8",
                    "-cp", cp, "-d", classes, *sorted((BASE / "src").rglob("*.java"))], check=True)
    artifact = package(classes, libs)
    if args.test or args.versions:
        analysis = fetch("asm-analysis.jar", args.deps, root)
        tests = root / "tests"
        cp = os.pathsep.join([str(classes), cp, str(analysis), str(tests)])
        subprocess.run([java("javac"), "-encoding", "UTF-8", "-cp", cp, "-d", tests,
                        *sorted((BASE / "test").rglob("*.java"))], check=True)
        cmd = [java("java"), "-Xverify:all", "-cp", cp]
        if args.test:
            subprocess.run([*cmd, "dev.chelauncher.vanilla.OptimizerTest"], check=True)
            test_frame_writer(java("java"), tests, root, artifact)
        if args.versions:
            check_profiles(cmd, args.versions)
    for name, data in [("vanilla-optimizer.jar", artifact), (LWJGL, lwjgl.read_bytes())]:
        path = OUTPUT / name
        if args.check:
            if path.read_bytes() != data:
                raise ValueError(f"Stale embedded file {path}")
        else:
            OUTPUT.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        print(name, hashlib.sha256(data).hexdigest())


def test_frame_writer(java, tests, root, artifact):
    jar = root / "agent.jar"
    jar.write_bytes(artifact)
    for mode, enabled in [("optimize", False), ("measure", True), ("optimize", True)]:
        path = root / f"frames-{mode}-{enabled}.json"
        command = [java, "-Xverify:all", "-Xmx128m", "-cp", tests]
        if enabled:
            command.append("-Dchelauncher.frames=true")
        command += [f"-javaagent:{jar}=1.21.1,{mode}", "dev.chelauncher.vanilla.FrameWriterTest"]
        subprocess.run(command, env={**os.environ, "CHELAUNCHER_FRAME_FILE": str(path)}, check=True)
        if path.exists() != enabled:
            raise AssertionError(f"Unexpected frame report state ({mode}, {enabled})")
        if enabled and json.loads(path.read_bytes()) != {
            "frameCount": 600, "durationMs": 6000, "averageFps": 100.0,
            "p95Ms": 10.0, "p99Ms": 10.0, "over50Ms": 0, "over100Ms": 0
        }:
            raise AssertionError("Unexpected frame timing report")
    print("Verified packaged agent and opt-in shutdown reports")


def check_profiles(cmd, versions):
    rules = []
    game = None
    for line in (BASE / "profiles.txt").read_text(encoding="ascii").splitlines():
        if line.startswith("game "):
            _, version, _, sha1 = line.split()
            game = versions / version / (version + ".jar")
            if not game.is_file():
                game = None
            elif hashlib.sha1(game.read_bytes()).hexdigest() != sha1:
                raise ValueError(f"Unknown client {game}")
        elif game:
            rules.append(f"{game}\t{line}\n")
    if not rules:
        raise ValueError(f"No supported clients in {versions}")
    subprocess.run([*cmd, "dev.chelauncher.vanilla.ProfileCheck"], input="".join(rules),
                   encoding="utf-8", check=True, stdout=subprocess.DEVNULL)
    print("Validated game class transformations", len(rules))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jdk", type=Path, help="JDK home (tested on OpenJDK 25.0.2)")
    parser.add_argument("--deps", type=Path, help="Read pinned dependencies from a local folder")
    parser.add_argument("--test", action="store_true", help="Run the Java test suite")
    parser.add_argument("--versions", type=Path, help="Also verify classes in local vanilla versions")
    parser.add_argument("--check", action="store_true", help="Verify packaged files without writing")
    with tempfile.TemporaryDirectory() as folder:
        run(Path(folder), parser.parse_args())
