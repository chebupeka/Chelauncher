"""Build the opt-in CJAVA measurement module without downloading runtime code."""
from pathlib import Path
import argparse, io, json, os, subprocess, tempfile, zipfile

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / "crates/chelauncher-minecraft/optimizer"


def archive(files):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as jar:
        for name, blob in sorted(files.items()):
            info = zipfile.ZipInfo(name)
            info.create_system = 0
            jar.writestr(info, blob, zipfile.ZIP_DEFLATED, compresslevel=9)
    return data.getvalue()


def build(tmp, opt):
    java, javac = [str(opt.jdk / "bin" / name) if opt.jdk else name for name in ("java", "javac")]
    asm = OUT / "vanilla-optimizer.jar"
    destination = tmp / "classes"
    command = [javac, "-J-Xmx128m", "--release", "17", "-g:none", "-encoding", "UTF-8"]
    subprocess.run([*command, "-d", destination, "-cp", asm, *sorted(HERE.glob("*.java"))], check=True)
    with zipfile.ZipFile(asm) as source:
        agent = {name: source.read(name) for name in source.namelist()
                 if name.startswith("dev/chelaunch/asm/") or name == "META-INF/ASM-LICENSE.txt"}
    agent["META-INF/MANIFEST.MF"] = (
        b"Manifest-Version: 1.0\r\nPremain-Class: dev.chelauncher.cjava.Agent\r\n"
        b"Boot-Class-Path: cjava-runtime.jar\r\n\r\n")
    agent["cjava-targets.txt"] = (HERE / "targets.txt").read_text().encode()
    runtime = {}
    for path in destination.rglob("*.class"):
        group = agent if path.stem == "Agent" else runtime
        group[path.relative_to(destination).as_posix()] = path.read_bytes()
    jars = {"cjava-live.jar": archive(agent), "cjava-runtime.jar": archive(runtime)}
    for name, data in jars.items():
        (tmp / name).write_bytes(data)
    if opt.test or opt.probe or opt.test_only:
        cp = os.pathsep.join([".", "cjava-live.jar", "cjava-runtime.jar"])
        subprocess.run([*command, "-cp", cp, "-d", ".", *sorted((HERE / "test").glob("*.java"))], cwd=tmp, check=True)
        samples = tmp / "samples-out"
        subprocess.run([*command, "-cp", cp, "-d", samples, *sorted((HERE / "test" / "fixture").glob("*.java"))], cwd=tmp, check=True)
        (tmp / "mods").mkdir()
        for f in samples.rglob("*.class"):
            jar = tmp / "mods" / (f.stem + ".jar")
            jar.write_bytes(archive({f.relative_to(samples).as_posix(): f.read_bytes()}))
        cmd = [java, "-Xmx96m", "-Xverify:all", "-cp", cp]
        subprocess.run([*cmd, "dev.chelauncher.cjava.PolicyTest"], cwd=tmp, check=True)
        for version, path, count in opt.probe:
            subprocess.run([*cmd, "dev.chelauncher.cjava.Probe", version, Path(path).resolve(), count], cwd=tmp, check=True)
        for kind in ("glfw", "sdl"):
            folder = tmp / kind
            folder.mkdir()
            env = dict(os.environ, CHELAUNCHER_CJAVA_DIR=str(folder),
                       CHELAUNCHER_CJAVA_OPTIONS="60,0,9,1,1,1,0", CHELAUNCHER_CJAVA_MODS="1")
            launch = [java, "-Xmx96m", "-Xverify:all", "-javaagent:cjava-live.jar=26.3",
                      "-cp", os.pathsep.join([".", "mods/*"]), "net.minecraft.client.Minecraft"]
            if opt.timed:
                env["CHELAUNCHER_LONG_TEST"] = "1"
            if kind == "glfw":
                launch.append(kind)
            subprocess.run(launch, cwd=tmp, env=env, check=True, timeout=30)
            report = json.loads((folder / "summary.json").read_text())
            assert report["baseChunks"] == 16
            if opt.timed:
                assert report["durationMs"] > 10000 and report["changes"] and report["gpuBusy"]
                assert report["peakCpu"] == 78 and report["peakGpu"] == 73 and report["ecoSamples"] >= 1
            else:
                assert report["frames"] == 0
            import base64
            rows = {base64.b64decode(key).decode(): int(ms) for key,ms in
                    (line.split() for line in (folder / "entrypoints.txt").read_text().splitlines())}
            assert sorted(rows) == ["Example.jar","ForgeExample.jar"], rows
            assert rows["Example.jar"] >= 40 and rows["ForgeExample.jar"] >= 55
    for name, data in jars.items():
        if opt.check:
            if (OUT / name).read_bytes() != data:
                raise RuntimeError("Rebuild " + name)
        elif not opt.test_only:
            (OUT / name).write_bytes(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jdk", type=Path)
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--test-only", action="store_true", help="Test temporary jars without changing the shipped binaries")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--timed", action="store_true")
    parser.add_argument("--probe", nargs=3, action="append", default=[], metavar=("VERSION","CLIENT_JAR","HOOKS"))
    with tempfile.TemporaryDirectory() as work:
        build(Path(work), parser.parse_args())
