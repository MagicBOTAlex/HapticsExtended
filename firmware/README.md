# Haptics Extended — device firmware

Standalone ESP-IDF firmware for a haptic device. Extracted from the HapticEngine
that used to live inside OpenIris, so a board that only drives motors no longer
has to run an eye-tracking firmware.

Haptics Extended POSTs `{"strength": 0..100}` to `http://<device>:82/<channel>`;
this serves those endpoints and drives one PWM channel per motor.

## Setup

```sh
cp src/credentials.h.example src/credentials.h   # then fill in SSID/password
pio run -t upload
pio run -t monitor
```

`src/credentials.h` is gitignored. Do not commit WiFi passwords.

The console runs on the C3's **USB Serial/JTAG**, not UART0. That is deliberate:
UART0 on the ESP32-C3 is GPIO20/21, and GPIO20 drives a motor gate. The setting
lives in `sdkconfig.defaults`.

## The board

**Pulse C3** — a four-channel low-side MOSFET carrier for a Seeed XIAO ESP32-C3,
powered from USB 5 V with no battery. Design lives in a separate repository:
`vibration-controller`, board `boards/pulse-c3` (KiCad, title "Pulse C3 · XIAO
ESP32-C3, USB powered", rev A).

![Pulse C3 board, top](../docs/images/pulse-c3-board-top.png)

*KiCad 3D render, top: copper layout and MOSFET positions. The XIAO, motor
connectors, button and resistors have no usable 3D models, so they are missing
here; the photo below shows them. The real board is single-sided bare copper,
home-etched, with no solder mask or silkscreen. The green is the renderer's
default.*

![Assembled Pulse C3 board](../docs/images/pulse-c3-assembled-photo.jpg)

*The assembled board on 0.1 inch grid paper, turned 90° clockwise from the render
above. Left: the XIAO, reflowed flat onto its pads. Middle: the four 47 kΩ
through-hole gate pulldowns, soldered on the copper side, and the four D4184
MOSFETs in TO-252. Right: four JST XH 2.50 mm motor connectors, overhanging the
board edge. Bottom left: the side button.*

Copper artwork for home etching: [`docs/images/pulse-c3-etch-mirrored-2x2.svg`](../docs/images/pulse-c3-etch-mirrored-2x2.svg)
(mirrored, 2×2 up, for toner transfer).

### Schematic

[![Pulse C3 schematic](../docs/images/pulse-c3-schematic.png)](../docs/images/pulse-c3-schematic.pdf)

*Click for the PDF. `WAKE_N` is the side button. The numbers on `U1` are symbol
pin numbers; the `D` names match the XIAO's own labels.*

### Enclosure

![Exploded view: lid, board, base](../docs/images/pulse-c3-enclosure-exploded.png)

| Lid off | Closed, connector side |
|---|---|
| ![Board in the base](../docs/images/pulse-c3-enclosure-open.png) | ![Closed case](../docs/images/pulse-c3-enclosure-closed.png) |

*Rendered from the printable base and lid and the KiCad board. The XIAO,
connectors, resistors and button are simplified stand-ins.*

Print `mech/pulse-c3-base.stl` and `mech/pulse-c3-lid.stl` from the
`vibration-controller` repository. The lid prints upside down, flat face on the
bed. Closed, the case is 10.6 mm tall.

The board rests on the floor of the base and is not glued. Four posts under the
lid hold it down through small pads of 1 mm soft, non-conductive foam. Dry-fit
it, check USB and the button, then glue the lid to the rim of the base.

The lid numbers the ports **1 2 3 4** from left to right, and `Motor1`-`Motor4`
follow the lid. The KiCad files number the two middle channels the other way
round: port 2 is `J3` (`Q3`, `R3`, net `DRV3`) and port 3 is `J2` (`Q2`, `R2`,
net `DRV2`).

## Channels

Edit the table at the top of `src/motors.c`. Each entry's `name` becomes its URL
path, so it must match the `dest` in your routes.

| Channel | GPIO | XIAO pin | Schematic |
|---|---|---|---|
| `Motor1` | 10 | D10 | Q1 gate + R1 → J1 |
| `Motor2` | 20 | D7 | Q3 gate + R3 → J3 |
| `Motor3` | 7 | D5 | Q2 gate + R2 → J2 |
| `Motor4` | 6 | D4 | Q4 gate + R4 → J4 |

Channels are named by the port number on the lid, not by what the motor does. An
endpoint addresses a motor directly; meaning is assigned by whichever route
targets it, so `/pat_left` → `/Motor2` is a decision in your settings, not in
the firmware.

Example route in `HapticExtendedSettings.json`:

```json
{
  "src": "/avatar/parameters/pat_left",
  "dest": "http://192.168.50.55:82/Motor2",
  "mapping": { "from": {"upper": 1, "lower": 0.5},
               "to":   {"upper": 100, "lower": 0} }
}
```

`src` has to be the full OSC address VRChat sends, which is
`/avatar/parameters/<ParameterName>`. The app's Testing tab lists the addresses
actually arriving, so you can copy one instead of guessing.

Routes point at a literal IP, so give the board a DHCP reservation or set
`WIFI_STATIC_IP` in `credentials.h` — otherwise the routes break when the lease
changes.

## Endpoints

| Method | Path | Response |
|---|---|---|
| `POST` | `/<channel>` | `OK` — body `{"strength": 0..100}` |
| `GET` | `/ping` | `pong` |
| `GET` | `/` | `Haptic engine is running` |
| `GET` | `/status` | JSON: every channel's strength, duty, GPIO |
| `OPTIONS` | `/*` | CORS preflight |

`400` on a missing or non-numeric `strength`, `400` on a bad body length.
CORS allows `http://localhost:1420`, the Tauri dev origin, as the original did.

`/status` is the quick way to tell a dead motor from a route that never arrives:

```sh
curl -s http://192.168.50.55:82/status
curl -s -XPOST -H 'Content-Type: application/json' \
     -d '{"strength":40}' http://192.168.50.55:82/Motor2
```

## What changed from the OpenIris original

Behaviour on the wire is identical. These are the differences:

**Bugs fixed.** The original registered its `OPTIONS /*` handler against an
uninitialised server handle *before* `httpd_start()`, so CORS preflight never
worked; it also never set `uri_match_fn`, so `"/*"` would only have matched the
literal two-character URI. `httpd_req_recv()` is now looped, since one call can
return a partial body. `ctrl_port` is left at its default instead of being set
to the HTTP port.

**Safety added.** Gates are driven low before the PWM peripheral is configured,
so a reset cannot leave a motor running. Channels are zeroed if nothing
refreshes them for `FAILSAFE_MS` (5 s; Haptics Extended repeats every 2 s), and
on WiFi disconnect. The original had neither — a crashed app left the motors on.
Set `FAILSAFE_MS` to 0 to restore the old behaviour.

**PWM frequency.** The original used Arduino `analogWrite()`, roughly 1 kHz and
audible. This uses LEDC at 16 kHz. Lower `PWM_FREQ_HZ` in `src/config.h` to
reproduce the original feel.

**No cJSON.** ESP-IDF 6 dropped it from the core components, so the single
`strength` field is extracted directly. `json_number_field()` in `src/api.c` is
not a general JSON parser and does not claim to be — the only producer is
Haptics Extended's `serde_json`.

## Configuration

`src/config.h`:

| Setting | Default | Notes |
|---|---|---|
| `HTTP_PORT` | 82 | Matches the original and the example routes |
| `STRENGTH_MAX` | 100 | Strength is a percentage, as in the original |
| `PWM_FREQ_HZ` | 16000 | Original was ~1 kHz |
| `MOTOR_DUTY_CAP` | 255 | No cap, as the original. **Lower it if the motor rail exceeds the motors' rating** — 3 V motors on a 5 V rail want ~153 (60 %) |
| `FAILSAFE_MS` | 5000 | 0 disables |

## Toolchain note

Pinned to the default `espressif32` platform (ESP-IDF 6.0). Pinning back to
`espressif32@6.13.0` (IDF 5.5.3) does not work on this machine: provisioning
that IDF's Python venv needs `idf_component_manager` → `pydantic-core`, which
has no wheel for Python 3.14 and fails to build from source because the rustup
linker wrapper is broken.

## Status

Compiles clean — 27.6 % flash, 9.6 % RAM. **Not yet run on hardware.** Before
connecting motors, check one channel with an LED and series resistor and confirm
that a low strength gives a low duty and that 0 is genuinely off.
