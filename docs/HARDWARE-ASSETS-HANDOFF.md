# Handoff — Pulse C3 hardware assets (KiCad + 3D)

Produce accurate images of the **Pulse C3** board and enclosure for
`firmware/README.md`, so someone else can rebuild the device. Firmware and
software are done and are **not** part of this task.

> **Status 2026-12-22: both tasks are done.** Images are in `docs/images/` and
> embedded in `firmware/README.md`. Two statements below are out of date:
>
> - **Task 1 blocker:** the KiCad build that wrote the schematic is
>   `/nix/store/g9b9qkcb6gi33aqz5vs5108f061zznv2-backplane-kicad-10.99.0-bp.13.6/share/backplane-kicad/bin/kicad-cli`.
> - **Trap 2:** a photo of the assembled C3 now exists,
>   `docs/images/pulse-c3-assembled-photo.jpg`.

## Repositories

| What | Path | Notes |
|---|---|---|
| Hardware design | `/home/botmain/vibration-controller` | git, backplane-managed. Active board: `boards/pulse-c3` |
| Consumer | `/home/botmain/Desktop/projects/2026/HapticsExtended` | git. Images go in `docs/images/`, referenced from `firmware/README.md` |

The device: Seeed XIAO ESP32-C3 reflowed flat onto a single-sided home-etched
carrier, four brushed ERM motors switched low-side by D4184 MOSFETs in TO-252,
47 kΩ through-hole gate pulldowns, four JST XH 2.50 mm connectors, one side
button, USB 5 V only, no battery. Design intent: `.backplane/intent.md`.

## Already done

| File | How |
|---|---|
| `docs/images/pulse-c3-board-top.png` | `nix shell nixpkgs#kicad-unstable -c kicad-cli pcb render --side top --width 1600 --height 1200 -o OUT.png boards/pulse-c3/pulse-c3.kicad_pcb` |
| `docs/images/pulse-c3-etch-mirrored-2x2.svg` | copied from `vibration-controller/mfg/pulse-c3/` |

## Task 1 — schematic image (blocked, needs a newer KiCad)

`firmware/README.md` has a placeholder pointing at this file. It needs a
rendered schematic so others can build the board.

**The blocker.** `boards/pulse-c3/pulse-c3.kicad_sch` is file format
`20261130`, `generator_version "10.99"`.

- Installed `kicad-cli` is **10.0.8** → refuses: *"created with a more recent
  version … need 10.99 or later (file format dated 20261031 or later)"*.
- nixpkgs `kicad-unstable` (`4e769b0965`, reports `10.99.0`) **opens the PCB**
  (format `20261031`) but fails the schematic with a bare
  `Failed to load schematic`. Its snapshot predates sch format `20261130`.

So a KiCad nightly at least as new as the one that saved the file on 2026-12-20
is required. Options, cheapest first:

1. Ask the owner which KiCad binary wrote it and reuse that.
2. Export from the GUI on the machine that has it (`File → Plot`, SVG or PDF).
3. Find/build a newer nightly than `4e769b0965`.

**Once a new enough `kicad-cli` exists:**

```sh
cd /home/botmain/vibration-controller/boards/pulse-c3
kicad-cli sch export svg -o /tmp/opencode/kicad pulse-c3.kicad_sch
kicad-cli sch export pdf -o /tmp/opencode/kicad/pulse-c3-schematic.pdf pulse-c3.kicad_sch
```

Then rasterise to PNG. **`inkscape` is installed; `rsvg-convert` and
`ImageMagick` are not.**

```sh
inkscape --export-type=png --export-dpi=200 \
  -o docs/images/pulse-c3-schematic.png /tmp/opencode/kicad/pulse-c3.svg
```

Drop it in `docs/images/`, embed it in `firmware/README.md` under "The board",
and delete the placeholder blockquote that points here.

## Task 2 — enclosure / 3D renders

`vibration-controller/mech/` has the current C3 enclosure:

```
pulse-c3-base.sc / .step / .stl
pulse-c3-lid.sc  / .step / .stl
pulse-c3-board.glb
```

`openscad`, `freecad` and `freecad-cli` are all installed. A render of the
assembled case (base + lid + board) would make the README much clearer. Nothing
has been produced for this yet.

## Traps — all verified, do not repeat these

**1. `vibration-controller/mfg/schematic.pdf` is the WRONG board.** It is the
old nRF52840 design: its text contains `VBAT`, `WAKE_N` and the `USB LEFT` /
`USB RIGHT` SuperMini socket rows (J5/J6, 12 pins each). Dated 2026-12-19, which
predates `boards/pulse-c3` (added 2026-12-20). Everything in `mfg/` root is from
that older generation. Only `mfg/pulse-c3/` is current.

**2. `vibration-controller/images/IMG_20261219_*.jpg` are also the wrong board.**
Six photos, git-confirmed added 2026-12-19, before `boards/pulse-c3` existed, so
they show the nRF52840 build. **There is no photo of the assembled C3 device.**
If the README should show the real thing, someone has to take one.

**3. `vibration-controller/extra/export.sh` is stale.** It targets
`boards/pulse/pulse`, which does not exist — the boards are `pulse-c3` and
`pulse-edge`. `export-pulse-edge.sh` covers the old board. A pulse-c3 equivalent
needs writing, and would be the clean fix for Task 1.

**4. `nix run nixpkgs#kicad-unstable -- kicad-cli …` does not work.** That runs
the *kicad GUI* and passes `kicad-cli` to it as an argument, producing confusing
`Unknown option` errors that look like a broken CLI. Use
`nix shell nixpkgs#kicad-unstable -c kicad-cli …`.

**5. `kicad-unstable` is fully cached** — 574 MiB fetch, no source build.

**6. `find` is blocked outside the workspace on this machine** and returns empty
*silently*, which reads as "file absent". Use `ls` / `grep` to check existence.

## Pin map — ground truth for captions

Confirmed against the schematic's references (`U1`, `Q1`–`Q4`, `R1`–`R4`,
`J1`–`J4`, `SW1`) and nets (`DRV1`–`DRV4`, `MOTOR 1`–`MOTOR 4`, `+5V`, `VBUS`),
and matching the shipping firmware:

| Channel | GPIO | XIAO pin | Chain |
|---|---|---|---|
| `Motor1` | 10 | D10 | Q1 gate + R1 → J1 |
| `Motor2` | 7 | D5 | Q2 gate + R2 → J2 |
| `Motor3` | 20 | D7 | Q3 gate + R3 → J3 |
| `Motor4` | 6 | D4 | Q4 gate + R4 → J4 |
| button | 4 | D2 | SW1 → GND |

`5V` feeds the + pin of all four motor connectors; `GND` is the ground pour.
`D0/D1/D3/D6/D8/D9/3V3` unconnected. GPIO2/8/9 are ESP32-C3 strapping pins and
GPIO21 is UART0 TX — all deliberately avoided for gate drives.

**Unverified:** which physical motor position each `J1`–`J4` corresponds to on a
worn device. Nothing has confirmed left/right orientation, and no motor has ever
been driven above `strength: 0`. Do not assert an orientation in a caption.

**Also note:** GPIO20 is UART0 RX, so the firmware console runs on the C3's
native USB Serial/JTAG. Any doc that tells people to watch UART0 is wrong.

## Current device state, for context

The board is flashed and on the network at `192.168.50.55:82`, serving
`/Motor1`…`/Motor4`, `/ping`, `/`, `/status`. `curl -s http://192.168.50.55:82/status`
reports the live channel map. The firmware source is in this repo under
`firmware/` and does not need changes for this task.
