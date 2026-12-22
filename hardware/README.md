# Pulse C3 — hardware

Four-channel low-side MOSFET carrier for a Seeed XIAO ESP32-C3. USB 5 V only, no
battery. Single-sided 1.5 mm fiberglass, bare copper, no solder mask or
silkscreen — designed for home etching and hot-plate reflow.

Pinout, endpoints and flashing are in [`../firmware/README.md`](../firmware/README.md).

## Files

| Path | What |
|---|---|
| `pulse-c3/` | KiCad project — schematic, PCB, local symbols and footprint |
| `mech/pulse-c3-base.*` | Enclosure base: editable source, STEP, printable STL |
| `mech/pulse-c3-lid.*` | Enclosure lid, same three formats |
| `mfg/pulse-c3-etch-mirrored-2x2.svg` | Copper artwork, mirrored, 2×2 up, for toner transfer |

The KiCad files were saved by a 10.99 nightly. KiCad 10.0.x will refuse to open
them.

## Parts

User-supplied D4184 in TO-252, 47 kΩ through-hole pulldowns, JST XH 2.50 mm laid
sideways, SHOU HAN TS36CA-0.6 side button, Seeed XIAO ESP32-C3 reflowed flat onto
the castellated pads.

No discrete flyback diodes or capacitors on the carrier. All four motor positives
sit on USB 5 V in copper; each switched drain is independent. GPIO2/8/9 are
ESP32-C3 strapping pins and GPIO21 is UART0 TX — all avoided for gate drives.

## Printing the case

Print `mech/pulse-c3-base.stl` and `mech/pulse-c3-lid.stl`. The lid prints upside
down, flat face on the bed. Closed, the case is 10.6 mm tall.

The board rests on the floor of the base and is not glued. Four posts under the
lid hold it down through small pads of 1 mm soft, non-conductive foam. Dry-fit it,
check USB and the button, then glue the lid to the rim of the base.

The lid numbers the ports **1 2 3 4** from left to right, and `Motor1`-`Motor4`
follow the lid. The KiCad files number the two middle channels the other way
round: port 2 is `J3` (`Q3`, `R3`, net `DRV3`) and port 3 is `J2` (`Q2`, `R2`,
net `DRV2`).

## Provenance and licence

Developed in a separate design repository and copied here so the device and its
firmware live together. `pulse-c3/Seeed_Studio_XIAO_Series.kicad_sym` is Seeed
Studio's OPL symbol library, included unmodified for the XIAO symbol; it is
third-party and carries Seeed's own terms.

The rest of this directory has no explicit licence of its own. The repository's
`package.json` declares MIT for the software, which does not automatically
describe hardware. **If you want others to reuse the board, state a hardware
licence** — CERN-OHL-S or CC BY-SA are the usual choices.
