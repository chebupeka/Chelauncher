"""Offline, alternating-JVM microbenchmarks using an installed vanilla client."""
from argparse import ArgumentParser
from hashlib import sha1
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
import json
import os
import platform
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
AGENTS = HERE.parents[2] / "crates/chelauncher-minecraft/optimizer"
PROBES = {
    "1.21.1": ("QuadProbe", "vertices", ("block", "general")),
    "26.3": ("ModernProbe", "modern", ("block", "item", "glint")),
    "26.4": ("SectionProbe", "section", ("flat", "cube", "mixed", "unique", "equal")),
    "26.4.1": ("SectionProbe", "section", ("flat", "cube", "mixed", "unique", "equal")),
    **{v: ("MemoryProbe", "memory", ("LWJGL",)) for v in ("26.1", "26.1.1", "26.1.2")},
}

VERTICES = {}
PROFILES = {}
for row in (HERE.parent / "profiles.txt").read_text(encoding="ascii").splitlines():
    fields = row.split()
    if fields[0] == "game":
        game_version = fields[1]
        PROFILES[game_version] = (int(fields[2]), fields[3], [])
        continue
    PROFILES[game_version][2].append((fields[0], fields[1]))
    if fields[0] == "vertex":
        VERTICES[game_version] = (fields[1], fields[3])


def digest(path):
    with path.open("rb") as stream:
        hasher = sha1()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            hasher.update(block)
        return hasher.hexdigest()


def classpath(args, destination):
    version = args.version
    folder = (args.versions or args.minecraft / "versions" / version).resolve()
    jar = folder / (version + ".jar")
    meta = json.loads((folder / (version + ".json")).read_bytes())
    expected = PROFILES[version][1]
    if meta["id"] != version or digest(jar) != expected:
        raise ValueError(f"Unrecognized client {jar}")

    libraries = [args.minecraft / "libraries", *args.libraries]
    native = {"win32": "windows", "darwin": "macos", "linux": "linux"}[sys.platform]
    if platform.machine().lower() in {"aarch64", "arm64"}:
        native += "-arm64"
    os_name = {"win32": "windows", "darwin": "osx", "linux": "linux"}[sys.platform]
    entries = [destination, jar]
    for lib in meta["libraries"]:
        rules = lib.get("rules", [])
        allowed = not rules
        for rule in rules:
            selector = rule.get("os", {})
            if "name" in selector and selector["name"] != os_name:
                continue
            if "arch" in selector and not re.fullmatch(selector["arch"], platform.machine().lower()):
                continue
            if "features" not in rule:
                allowed = rule["action"] == "allow"
        if not allowed:
            continue
        artifact = lib.get("downloads", {}).get("artifact")
        if not artifact:
            continue
        if ":natives-" in lib["name"] and not lib["name"].endswith(":natives-" + native):
            continue
        relative = Path(artifact["path"])
        if relative.is_absolute() or ".." in relative.parts or relative.drive:
            raise ValueError(f"Unsafe library path {relative}")
        for root in libraries:
            path = root.resolve() / relative
            if path.is_file() and path.stat().st_size == artifact["size"] and digest(path) == artifact["sha1"]:
                entries.append(path)
                break
        # Some launchers install only libraries selected by OS-specific rules.
        # Missing required classes will fail the probe rather than trigger a download.
    return os.pathsep.join(map(str, dict.fromkeys(entries))), (args.natives or folder / "natives").resolve()


def execute(command, cwd, env=None):
    result = subprocess.run(command, cwd=cwd, env=env, capture_output=True, encoding="utf-8",
                            errors="replace", timeout=240, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode:
        raise RuntimeError(result.stdout[-1000:] + "\n" + result.stderr[-2500:])
    return result


def verify(args, directory):
    major, _, rules = PROFILES[args.version]
    cp, natives = classpath(args, directory)
    javac = args.jdk.resolve() / "bin/javac"
    java = args.java.resolve() if args.java else args.jdk.resolve() / "bin/java"
    agent = AGENTS / "vanilla-optimizer.jar"
    fixture = HERE.parent / "test/dev/chelauncher/vanilla/FrameWriterTest.java"
    execute([javac, "--release", "8", "-Xlint:-options", "-proc:none", "-cp", agent, "-d", directory,
             HERE / "LinkageProbe.java", fixture], directory)
    cmd = [java, "-Xverify:all", "-Xmx512M", "-Djava.library.path=" + str(natives), "-Dchelauncher.frames=true"]
    if major == 25:
        cmd.append("--enable-native-access=ALL-UNNAMED")
    cmd.append(f"-javaagent:{agent}={args.version},optimize")
    if args.version in ("26.1", "26.1.1", "26.1.2"):
        cmd.append(f"-javaagent:{AGENTS / 'lwjgl-unsafe-agent-2.0.jar'}")
    cmd.extend(["-cp", cp, "dev.chelauncher.lab.LinkageProbe", *(name for _, name in rules)])
    report = directory / "stats.json"
    result = execute(cmd, directory, {**os.environ, "CHELAUNCHER_FRAME_FILE": str(report)})
    applied = set(re.findall(r"\[Chelauncher\] Applied (\w+) to (\S+)", result.stderr))
    if applied != set(rules) or len(applied) != len(rules):
        raise ValueError(f"Unexpected transformations for {args.version}\n" + result.stderr[-2500:])
    if json.loads(report.read_bytes()) != {
        "frameCount": 600, "durationMs": 6000, "averageFps": 100.0,
        "p95Ms": 10.0, "p99Ms": 10.0, "over50Ms": 0, "over100Ms": 0
    }:
        raise ValueError("Unexpected frame report")
    print(args.version, len(applied), "classes verified and synthetic frame report checked")


def check_vertices(args, directory):
    cp, natives = classpath(args, directory)
    javac = args.jdk.resolve() / "bin/javac"
    java = args.java.resolve() if args.java else args.jdk.resolve() / "bin/java"
    agent = AGENTS / "vanilla-optimizer.jar"
    execute([javac, "--release", "8", "-Xlint:-options", "-proc:none", "-cp", agent, "-d", directory,
             HERE / "VertexParity.java"], directory)
    samples = []
    for optimized in (False, True):
        # Both processes have access to the relocated ASM test dependency.
        # Only the second process installs the transformer.
        cmd = [java, "-Xverify:all", "-Xmx256M", "-Djava.library.path=" + str(natives)]
        if optimized:
            cmd.append(f"-javaagent:{agent}={args.version},optimize")
        cmd += ["-cp", str(agent) + os.pathsep + cp, "dev.chelauncher.lab.VertexParity", *VERTICES[args.version]]
        result = execute(cmd, directory)
        if optimized and "[Chelauncher] Applied vertex" not in result.stderr:
            raise RuntimeError("The vertex patch did not apply")
        record = directory / "recorded.bin"
        samples.append(record.read_bytes())
        record.unlink()
    if not samples[0] or samples[0] != samples[1]:
        raise ValueError(f"Different vertex arguments in {args.version}")
    print(args.version, "1024 quads,", len(samples[0]), "equal bytes")


def compare(args, directory):
    name, prefix, cases = PROBES[args.version]
    cp, natives = classpath(args, directory)
    javac = args.jdk.resolve() / "bin/javac"
    java = args.java.resolve() if args.java else args.jdk.resolve() / "bin/java"
    release = "17" if name == "QuadProbe" else "25"
    execute([javac, "--release", release, "-proc:none", "-cp", cp, "-d", directory,
             HERE / (name + ".java")], directory)
    flags = ["-Xmx512M", "-Xbatch", "-Djava.library.path=" + str(natives)]
    if release == "25":
        flags.append("--enable-native-access=ALL-UNNAMED")
    agents = [f"-javaagent:{AGENTS / 'vanilla-optimizer.jar'}={args.version},optimize"]
    if name == "MemoryProbe":
        agents.append(f"-javaagent:{AGENTS / 'lwjgl-unsafe-agent-2.0.jar'}")
    checks = {}
    samples = [[[] for _ in cases] for _ in range(2)]
    order = [0, 1, 1, 0, 1, 0, 0, 1]
    for i in range(args.runs):
        optimized = order[i % len(order)]
        cmd = [java, *flags, *(agents if optimized else []), "-cp", cp, "dev.chelauncher.lab." + name]
        result = execute(cmd, directory)
        if optimized and name != "MemoryProbe":
            target = {"QuadProbe": "vertex", "ModernProbe": "loop", "SectionProbe": "section"}[name]
            if "[Chelauncher] Applied " + target not in result.stderr:
                raise RuntimeError("The expected agent patch did not apply\n" + result.stderr[-1000:])
        for index, case in enumerate(cases):
            match = re.search(rf"mode{index} ([\d.]+) ns/quad ([\d.]+) B/quad", result.stdout)
            if not match:
                raise RuntimeError("No timing record for " + case + "\n" + result.stdout[-800:])
            raw = directory / f"{prefix}-{index}.bin"
            data = raw.read_bytes()
            raw.unlink()
            if not data or checks.setdefault(index, data) != data:
                raise ValueError(f"Different output bytes for {case} on run {i + 1}")
            samples[optimized][index].append(tuple(map(float, match.groups())))
        print("agent" if optimized else "plain", [s[-1] for s in samples[optimized]], flush=True)

    print("case | equal bytes | median ns/op (plain, agent) | allocated B/op (plain, agent)")
    for i, label in enumerate(cases):
        values = [[median(items) for items in zip(*pair[i])] for pair in samples]
        columns = [tuple(round(n, 3) for n in pair) for pair in zip(*values)]
        print(label, len(checks[i]), *columns, sep=" | ")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("version", choices=list(PROFILES))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check-vertices", action="store_true", help="Compare emitted arguments on 1.15 to 1.21.10")
    mode.add_argument("--verify", action="store_true", help="Check all transformations and the frame report in a JVM")
    parser.add_argument("--natives", type=Path, help="Override the local directory of extracted LWJGL libraries")
    parser.add_argument("--minecraft", type=Path, required=True, help="Local root with versions/ and libraries/")
    parser.add_argument("--jdk", type=Path, required=True, help="JDK 25 home")
    parser.add_argument("--java", type=Path, help="Optional compatible runtime executable for both runs")
    parser.add_argument("--versions", type=Path, help="Alternative folder containing the version .jar and .json")
    parser.add_argument("--libraries", type=Path, action="append", default=[], help="Additional local library root")
    parser.add_argument("--runs", type=int, default=8, help="Even number of separate JVMs, default 8")
    args = parser.parse_args()
    if args.runs < 2 or args.runs % 2:
        parser.error("--runs must be even and at least 2")
    with TemporaryDirectory(prefix="chelauncher-bench-") as directory:
        if args.verify:
            verify(args, Path(directory))
        elif args.check_vertices and args.version in VERTICES:
            check_vertices(args, Path(directory))
        elif not args.check_vertices and args.version in PROBES:
            compare(args, Path(directory))
        else:
            parser.error("The selected check is not implemented for this version")


if __name__ == "__main__":
    main()
