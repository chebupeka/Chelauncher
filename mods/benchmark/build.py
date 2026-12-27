"""Build the two private benchmark jars from the existing relocated ASM dependency."""
import argparse, io, json, os, subprocess, tempfile, zipfile
from pathlib import Path
BASE = Path(__file__).resolve().parent
OUT = BASE.parents[1] / "crates/chelauncher-minecraft/optimizer"


def archive(files):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as jar:
        for name, blob in sorted(files.items()):
            info = zipfile.ZipInfo(name)
            info.create_system = 0
            jar.writestr(info, blob, zipfile.ZIP_DEFLATED, compresslevel=9)
    return data.getvalue()


def build(tmp, opt):
    asm = OUT / "vanilla-optimizer.jar"
    tool = lambda name: str(opt.jdk / "bin" / name) if opt.jdk else name
    subprocess.run([tool("javac"), "--release", "17", "-g:none", "-encoding", "UTF-8", "-cp", asm,
                    "-d", tmp, BASE / "Meter.java", BASE / "BenchAgent.java"], check=True)
    package = "dev/chelauncher/bench/"
    clock, agent = package + "Meter.class", package + "BenchAgent.class"
    with zipfile.ZipFile(asm) as source:
        files = {name: source.read(name) for name in source.namelist()
                 if name.startswith("dev/chelaunch/asm/") or name == "META-INF/ASM-LICENSE.txt"}
    files["META-INF/MANIFEST.MF"] = (
        b"Manifest-Version: 1.0\r\nPremain-Class: dev.chelauncher.bench.BenchAgent\r\n"
        b"Boot-Class-Path: clock.jar\r\n\r\n")
    files[agent] = (tmp / agent).read_bytes()
    artifacts = {"clock.jar": archive({clock: (tmp / clock).read_bytes()}), "benchmark.jar": archive(files)}
    for name, data in artifacts.items():
        (tmp / name).write_bytes(data)
    if opt.test:
        subprocess.run([tool("javac"), "--release", "17", "-cp", os.pathsep.join([str(tmp), str(asm)]), "-d", tmp, *sorted((BASE / "test").rglob("*.java"))], check=True)
        if opt.probe:
            subprocess.run([tool("java"), "-cp", os.pathsep.join([".", "benchmark.jar"]),
                            "dev.chelauncher.bench.Probe", *[str(p.resolve()) for p in opt.probe]],
                           cwd=tmp, check=True)
        for mode, main in [("legacy", "org.lwjgl.glfw.GLFW"), ("modern", "net.minecraft.client.Minecraft")]:
            directory = tmp / mode
            directory.mkdir()
            (directory / "ready").touch()
            env = dict(os.environ, CHELAUNCHER_BENCH_DIR=str(directory), CHELAUNCHER_BENCH_SCENE="world")
            command = [tool("java"), "-Xverify:all", "-javaagent:benchmark.jar=" + mode, "-cp", ".", main]
            subprocess.run(command, cwd=tmp, env=env, check=True)
            version = "1.21.1" if mode == "legacy" else "26.3"
            command.insert(2, "-javaagent:" + str(asm.resolve()) + "=" + version + ",optimize")
            subprocess.run(command + (["timed"] if opt.timed else []), cwd=tmp, env=env, check=True, timeout=180)
            if opt.timed:
                result = json.loads((directory / "result.json").read_text())
                assert 60000 <= result["durationMs"] <= 65000 and result["frameCount"] >= 30
                assert 0 < result["p95Ms"] <= result["p99Ms"] <= 1000
                assert result["javaMajor"] >= 17 and result["heapMib"] > 0
                assert result["over100Ms"] <= result["over50Ms"] <= result["frameCount"]
                print(mode, "timed fixture completed, result verified, client closed", flush=True)
        env = dict(os.environ, CHELAUNCHER_BENCH_DIR=str(tmp), CHELAUNCHER_BENCH_SCENE="menu")
        subprocess.run([tool("java"), "-cp", ".", "dev.chelauncher.bench.ClockTest"], cwd=tmp, env=env, check=True)
        report = json.loads((tmp / "result.json").read_text())
        assert report["javaMajor"] >= 17 and report["heapMib"] > 0
        assert report["frameCount"] == 6000 and report["averageFps"] == 100 and report["durationMs"] == 60000
        assert report["over50Ms"] == 0 and report["p99Ms"] == 10
    for name, data in artifacts.items():
        if opt.check:
            assert (OUT / name).read_bytes() == data, name + " needs rebuild"
        else:
            (OUT / name).write_bytes(data)
        print(name, len(data))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--jdk", type=Path)
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--timed", action="store_true", help="With --test, run both 75 s synthetic clients to completion")
    parser.add_argument("--probe", nargs="+", type=Path, help="With --test, check local Minecraft 26.x or LWJGL GLFW jars")
    with tempfile.TemporaryDirectory() as tmp:
        build(Path(tmp), parser.parse_args())
