"""Run against a real Niri session with a synthetic, temporary FRM log."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

BINARY = Path("target/release/frm-gui")
HZ = os.sysconf("SC_CLK_TCK")


def window(pid):
    data = subprocess.check_output(["niri", "msg", "-j", "windows"])
    return next((w for w in json.loads(data) if w["pid"] == pid), None)


def sample(pid):
    root = Path("/proc") / str(pid)
    fields = (root / "stat").read_text().split()
    cpu = (int(fields[13]) + int(fields[14])) / HZ
    mem = {}
    for row in (root / "smaps_rollup").read_text().splitlines():
        if row.startswith(("Rss:", "Pss:")):
            key, number, _ = row.split()
            mem[key] = int(number) / 1024
    return time.monotonic(), cpu, mem


def measure(pid, name, action):
    start, cpu, _ = sample(pid)
    action()
    end, used, mem = sample(pid)
    seconds = end - start
    print(f"{name} ({seconds:.2f}s)  CPU {(used-cpu)*100/seconds:.2f}%  "
          f"RSS {mem['Rss:']:.2f} MiB  PSS {mem['Pss:']:.2f} MiB")


def verify(pid, log):
    assert window(pid) is None
    other = subprocess.run([BINARY], capture_output=True, timeout=3)
    assert other.returncode and b"already running" in other.stderr
    measure(pid, "Idle", lambda: time.sleep(5))

    def send(percent):
        log.write(f"  Downloading arcade.zip: {percent}% [{' .'*20}]\r" * 10)
        log.flush()

    send(0)
    time.sleep(1)
    popup = window(pid)
    assert popup and popup["app_id"] == "frm-gui"
    assert popup["is_floating"] and not popup["is_focused"]
    print("Floating, unfocused", popup["layout"]["window_size"])

    def transfer():
        # 100 batches/s, ten terminal redraws per batch, 10 percentage steps/s.
        start = time.monotonic()
        for i in range(1000):
            send(i // 10)
            time.sleep(max(0, start + (i + 1) / 100 - time.monotonic()))

    measure(pid, "Transfer", transfer)
    send(100)
    time.sleep(0.5)
    send(4)
    time.sleep(2.2)
    assert window(pid), "Old completion timer closed the next download"
    send(100)
    start = time.monotonic()
    time.sleep(2.35)
    assert window(pid), "Early hide"
    while window(pid):
        assert time.monotonic() - start < 3.0, "Did not hide"
        time.sleep(0.01)
    print(f"Hidden after {time.monotonic()-start:.3f}s")
    measure(pid, "Idle after completion", lambda: time.sleep(5))

    replacement = Path(log.name).with_suffix(".new")
    replacement.write_text('Error: Missing file [demo.json]\r\n'
                           'Script done on TEST [COMMAND_EXIT_CODE="0"]\n')
    replacement.replace(log.name)
    time.sleep(2.8)
    popup = window(pid)
    assert popup and not popup["is_focused"], "Error was not kept visible"
    Path(log.name).unlink()
    time.sleep(0.4)
    assert window(pid) is None
    print("Replacement, persistent error and deletion passed")


if __name__ == "__main__":
    print("Binary size", BINARY.stat().st_size, "bytes")
    with tempfile.TemporaryDirectory() as tmp:
        with (Path(tmp) / "frm.log").open("w") as log:
            log.write("Error: old entry\n")
            log.flush()
            process = subprocess.Popen([BINARY, "--log", log.name])
            try:
                time.sleep(0.3)
                assert process.poll() is None, "Stop any running frm-gui first"
                verify(process.pid, log)
                assert process.poll() is None
            finally:
                process.terminate()
                process.wait(timeout=5)
