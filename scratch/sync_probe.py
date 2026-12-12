"""Scratch, never merged: what a sync of the data file costs by where the pages written lie.

A file of FILE bytes is written whole and synced. Then, by turns, N pages of 4 KiB are written and the file synced
(F_FULLFSYNC, as the kernel's sync is on macOS): scattered, each in a 16 KiB stretch of its own; packed, four to a
stretch, the stretches scattered; as N/4 writes of 16 KiB; and in one run, a page a write. The stretches are drawn afresh each round, the same for all three shapes.
"""
import fcntl, os, random, sys, time

FILE = 4000 << 20
PAGE, STRETCH = 4096, 16384
F_FULLFSYNC = 51


def sync(fd):
    if sys.platform == "darwin":
        fcntl.fcntl(fd, F_FULLFSYNC)
    else:
        os.fsync(fd)


def main():
    print("ROW the system's page is", os.sysconf("SC_PAGESIZE"), "bytes on", sys.platform, flush=True)
    fd = os.open("probe.data", os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o600)
    block = os.urandom(1 << 20)
    for at in range(0, FILE, 1 << 20):
        os.pwrite(fd, block, at)
    sync(fd)
    stretches = FILE // STRETCH
    rng = random.Random(7)
    for pages in (2000, 10000, 40000):
        took = {"scattered": [], "pairs": [], "threes": [], "packed": [], "packed astride": [], "whole": [], "one run": []}
        for _ in range(7):
            order = list(took)
            rng.shuffle(order)
            for shape in order:
                # Each arm on stretches of its own, drawn afresh, so none finds what another brought in.
                drawn = rng.sample(range(stretches), pages)
                data = os.urandom(PAGE)
                began = time.perf_counter()
                if shape == "scattered":
                    for stretch in drawn:
                        os.pwrite(fd, data, stretch * STRETCH)
                elif shape == "pairs":
                    # Two pages to a piece, a piece to a stretch, from the stretch's start.
                    for stretch in drawn[: pages // 2]:
                        for nth in range(2):
                            os.pwrite(fd, data, stretch * STRETCH + nth * PAGE)
                elif shape == "threes":
                    for stretch in drawn[: pages // 3]:
                        for nth in range(3):
                            os.pwrite(fd, data, stretch * STRETCH + nth * PAGE)
                elif shape == "packed astride":
                    # Four pages to a piece, begun half way into a stretch, so a piece lies over two.
                    for stretch in drawn[: pages // 4]:
                        for nth in range(4):
                            os.pwrite(fd, data, min(stretch, stretches - 2) * STRETCH + (2 + nth) * PAGE)
                elif shape == "packed":
                    for stretch in drawn[: pages // 4]:
                        for nth in range(4):
                            os.pwrite(fd, data, stretch * STRETCH + nth * PAGE)
                elif shape == "whole":
                    for stretch in drawn[: pages // 4]:
                        os.pwrite(fd, data * 4, stretch * STRETCH)
                else:
                    # One run of the same pages, from an aligned place drawn this round, a page a write.
                    first = min(drawn[0], stretches - pages // 4 - 1) * STRETCH
                    for nth in range(pages):
                        os.pwrite(fd, data, first + nth * PAGE)
                wrote = time.perf_counter()
                sync(fd)
                took[shape].append((wrote - began, time.perf_counter() - wrote))
        for shape, each in took.items():
            syncs = sorted(sync for _, sync in each)
            writes = sorted(write for write, _ in each)
            print(
                f"ROW {pages} pages of 4 KiB, {shape}: the sync median {syncs[3] * 1e3:.1f} ms "
                f"(least {syncs[0] * 1e3:.1f}, most {syncs[-1] * 1e3:.1f}), the writes median {writes[3] * 1e3:.1f} ms",
                flush=True,
            )
    os.close(fd)
    os.unlink("probe.data")


main()
