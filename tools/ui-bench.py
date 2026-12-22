#!/usr/bin/env python3
"""Draw Home with Slint and with Freya, and compare what a frame costs
(decision 0068, src/uibench).

On this PC (`just ui-bench`), with the CPU: Slint's software renderer, as
the shell without a GPU, and Skia for Freya. With --gl also with OpenGL ES:
FemtoVG, as the shell on a GPU, and Skia. That needs Mesa, and the headers
of EGL, OpenGL and Wayland to build (Debian: libegl-dev libgl-dev
libgles-dev libwayland-dev). The driver is printed: with llvmpipe, OpenGL
runs on the CPU and says nothing about a GPU.

In the QEMU VM (`just ui-bench-vm`, after `just image`): the same programs
with the libraries they need, on a disk of their own, run from the VM's
root shell on its serial port. With the CPU only: the image has no libGL
for Skia's OpenGL build. --cpus and --mem change the VM's own defaults
(run-qemu.sh). Without /dev/kvm the figures mean nothing.

Times are for frames drawn one after the other, as fast as they go, on a
simulated 60 Hz clock. A machine that does other things gives other figures.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(REPO, "src/uibench")
IMAGES = os.path.join(REPO, "output/qemu/images")
HEAD = ("| Scenario | Renderer | Drawn | Mean | Median | p95 | p99 | CPU | > 16.7 ms | > 8.3 ms | RSS (MiB) |\n"
        "|---|---|---|---|---|---|---|---|---|---|---|")
# Where the bench's disk is mounted in the VM.
MOUNT = "/run/ui-bench"

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--4k", dest="uhd", action="store_true", help="3840x2160 instead of 1920x1080")
ap.add_argument("--frames", type=int, default=512, help="frames counted per scenario (default 512)")
ap.add_argument("--gl", action="store_true", help="also draw with OpenGL ES")
ap.add_argument("--shots", metavar="DIR", help="write the same frames of each as PNG instead of timing them")
ap.add_argument("--vm", action="store_true", help="run in the QEMU VM")
ap.add_argument("--images", default=IMAGES, help="the VM's images directory (default output/qemu/images)")
ap.add_argument("--cpus", help="the VM's processors")
ap.add_argument("--mem", help="the VM's memory")
ap.add_argument("--boot-timeout", type=int, default=120, metavar="S", help="for the VM to boot (default 120)")


def build(gl):
    """The two programs, and each renderer's: [(renderer, program)]."""
    programs = {}
    for toolkit in ("slint", "freya"):
        here = os.path.join(BENCH, toolkit)
        subprocess.run(["cargo", "build", "--release", "--locked"] + (["--features", "gl"] if gl else []),
                       cwd=here, check=True)
        target = os.environ.get("CARGO_TARGET_DIR", "target")
        programs[toolkit] = os.path.join(here, target, "release", "matte-uibench-" + toolkit)
    runs = [("slint-software", programs["slint"]), ("freya-skia-cpu", programs["freya"])]
    if gl:
        runs += [("slint-femtovg", programs["slint"]), ("freya-skia-gl", programs["freya"])]
    return runs


def show(rows):
    """The table, scenario by scenario."""
    order = []
    for r in rows:
        s = r.split("|")[1].strip()
        if s not in order:
            order.append(s)
    print(HEAD)
    for s in order:
        for r in rows:
            if r.split("|")[1].strip() == s:
                print(r)


def libraries(program):
    """What the dynamic linker loads for `program`, itself included."""
    out = subprocess.run(["ldd", program], check=True, capture_output=True, text=True).stdout
    if "not found" in out:
        sys.exit(f"ui-bench: {program} misses libraries:\n{out}")
    return re.findall(r"(/\S+) \(0x", out)


def make_disk(folder, runs, options):
    """An ext4 image with the programs, their libraries and a script."""
    root = os.path.join(folder, "root")
    os.makedirs(os.path.join(root, "lib"))
    lines = ["#!/bin/sh",
             "# The host's libraries: these programs were linked to them.",
             f"export FONTCONFIG_FILE={MOUNT}/fonts.conf"]
    linker = None
    for renderer, program in runs:
        shutil.copy(program, root)
        for lib in libraries(program):
            shutil.copy(lib, os.path.join(root, "lib"))
            if os.path.basename(lib).startswith("ld-linux"):
                linker = os.path.basename(lib)
        lines.append(f"{MOUNT}/lib/{linker} --library-path {MOUNT}/lib "
                     f"{MOUNT}/{os.path.basename(program)} {renderer} {' '.join(options)} || exit 1")
    script = os.path.join(root, "run")
    with open(script, "w") as f:
        f.write("\n".join(lines) + "\n")
    os.chmod(script, 0o755)
    # The programs bring the UI's fonts.
    with open(os.path.join(root, "fonts.conf"), "w") as f:
        f.write('<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "fonts.dtd">\n'
                "<fontconfig><cachedir>/tmp</cachedir></fontconfig>\n")
    size = sum(os.path.getsize(os.path.join(d, n)) for d, _, names in os.walk(root) for n in names)
    disk = os.path.join(folder, "bench.ext4")
    with open(disk, "wb") as f:
        f.truncate((size * 5 // 4 + (16 << 20)) >> 20 << 20)
    subprocess.run([mkfs(), "-q", "-F", "-d", root, disk], check=True)
    return disk


def mkfs():
    own = os.path.join(ARGS.images, "../host/sbin/mkfs.ext4")
    found = own if os.path.exists(own) else shutil.which("mkfs.ext4", path=os.environ["PATH"] + ":/sbin:/usr/sbin")
    return found or sys.exit("ui-bench: no mkfs.ext4 (e2fsprogs)")


class Serial:
    """The VM's serial port: what it said, and typing on it."""

    def __init__(self, process):
        self.process, self.text = process, ""
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        while chunk := os.read(self.process.stdout.fileno(), 4096):
            self.text += chunk.decode(errors="replace")

    def type(self, line):
        self.process.stdin.write(line.encode() + b"\n")
        self.process.stdin.flush()

    def wait(self, pattern, seconds, again=None):
        """The match of `pattern`; `again` is typed every 3 s until then."""
        end, typed = time.time() + seconds, 0
        while time.time() < end:
            if m := re.search(pattern, self.text):
                return m
            if self.process.poll() is not None:
                sys.exit(f"ui-bench: the VM stopped:\n{self.text[-3000:]}")
            if again and time.time() - typed > 3:
                typed = time.time()
                self.type(again)
            time.sleep(0.2)
        sys.exit(f"ui-bench: nothing from the VM matched {pattern!r} in {seconds} s:\n{self.text[-3000:]}")


def in_vm(runs, options):
    run = os.path.join(ARGS.images, "run-qemu.sh")
    if not os.path.exists(run):
        sys.exit(f"ui-bench: no {run}: build the image first (just image)")
    if not os.access("/dev/kvm", os.W_OK):
        print("ui-bench: no /dev/kvm: the VM is emulated, its figures mean nothing", file=sys.stderr)
    with tempfile.TemporaryDirectory(prefix="ui-bench-") as folder:
        disk = make_disk(folder, runs, options)
        # Not the data of `just run-qemu`.
        data = os.path.join(folder, "data.ext4")
        with open(data, "wb") as f:
            f.truncate(64 << 20)
        subprocess.run([mkfs(), "-F", "-q", "-L", "data", "-b", "4096", "-O", "verity,quota,project", data], check=True)
        command = [run, "headless", "--qmp", os.path.join(folder, "qmp.sock"), "--data", data, "--disk", disk]
        command += ["--cpus", ARGS.cpus] if ARGS.cpus else []
        command += ["--mem", ARGS.mem] if ARGS.mem else []
        vm = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        try:
            serial = Serial(vm)
            # The sums tell what the shell says from the echo of the typing.
            serial.wait(r"ui-bench-ready-42", ARGS.boot_timeout, again="echo ui-bench-ready-$((6 * 7))")
            serial.type(f"mkdir -p {MOUNT} && mount -t ext4 -o ro /dev/vdc {MOUNT} && {MOUNT}/run; "
                        "echo ui-bench-done-$((6 * 7))-$?; nproc; grep MemTotal /proc/meminfo; echo ui-bench-end-$((6 * 7))")
            code = serial.wait(r"ui-bench-done-42-(\d+)", 3600).group(1)
            serial.wait(r"ui-bench-end-42", 30)
        finally:
            vm.kill()
            vm.wait()
    text = serial.text.replace("\r", "")
    if code != "0":
        sys.exit(f"ui-bench: failed in the VM:\n{text[-3000:]}")
    after = text[text.index("ui-bench-done-42"):]
    cpus = re.search(r"^(\d+)$", after, re.M)
    memory = re.search(r"MemTotal:\s+(\d+)", after)
    print(f"In the VM: {cpus and cpus[1]} CPUs, {memory and int(memory[1]) // 1024} MiB seen by Linux\n")
    return re.findall(r"^\| .* \|$", text, re.M)


def main():
    if ARGS.vm and (ARGS.gl or ARGS.shots):
        sys.exit("ui-bench: --gl and --shots run on this PC only")
    runs = build(ARGS.gl)
    options = ["--frames", str(ARGS.frames)] + (["--4k"] if ARGS.uhd else [])
    size = "3840x2160" if ARGS.uhd else "1920x1080"
    if ARGS.shots:
        os.makedirs(ARGS.shots, exist_ok=True)
        for renderer, program in runs:
            subprocess.run([program, renderer, "--shots", ARGS.shots] + options, check=True)
        return
    print(f"Home at {size}, {ARGS.frames} frames a scenario, times in ms per frame drawn")
    if ARGS.vm:
        rows = in_vm(runs, options)
    else:
        print(f"On this machine: {len(os.sched_getaffinity(0))} CPUs\n", flush=True)
        rows = []
        # One process each: memory and caches are its own.
        for renderer, program in runs:
            out = subprocess.run([program, renderer] + options, check=True, stdout=subprocess.PIPE, text=True).stdout
            rows += [line for line in out.splitlines() if line.startswith("| ")]
    show(rows)


if __name__ == "__main__":
    ARGS = ap.parse_args()
    main()
