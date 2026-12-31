# Benchmark

Run `python3 bench/run.py`. Each program runs in its own headless GNOME 50.1 session with temporary settings and 5,000 short text items.

Measured on 2026-12-31: GTX 1650, NVIDIA driver 595.112.13, virtual 60 Hz monitor, 40 openings each, one run.

| | Kep 0.1.0 | CopyQ 13.0.0 |
| --- | --- | --- |
| Opening, median | **31 ms** | 65 ms |
| Opening, 95% within | **47 ms** | 77 ms |
| First opening, empty driver cache | 179 ms | **78 ms** |
| Idle CPU, of one core | 0.4% | **0.0%** |
| Private memory | 82 MB | **45 MB** |

How to read this:
- Kep opens from its shortcut. CopyQ opens the way a custom GNOME shortcut does it, by starting the command `copyq show`, and that start is part of its time.
- With the driver's cache kept, as on a computer in daily use, Kep's first opening took 40 to 78 ms in four runs with 10,000 items.
- Kep's idle CPU comes from a thread of NVIDIA's driver that wakes 100 times a second in every program that draws with the GPU. Drawn by the CPU, Kep uses none.
- CopyQ ran as a native Wayland program here. In that mode it may not see copies made in other programs on GNOME, so its idle numbers may leave out work it would do otherwise.
- Search in CopyQ was not measured. Kep's search over 10,000 items took at most 0.56 ms for 95% of queries, without drawing.
