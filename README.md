# Ai has now taken over development of this project

# Haptics Extended

OSC-driven haptics for VRChat. Inspired by [PatStrap](https://github.com/danielfvm/Patstrap),
but shares no code — and it is **not** compatible with PatStrap's ESP firmware.

A route maps an OSC address to a device URL; the app listens for VRChat's
parameters and POSTs a strength to the board, which drives the motors.

<img src="https://github.com/user-attachments/assets/bc366839-9bb0-49f8-915a-a872a9c8c591" width="300px"/>

## Hardware

Everything needed to build the device is in this repository — board, enclosure
and firmware.

![Assembled Pulse C3 board](docs/images/pulse-c3-assembled-photo.jpg)

**Pulse C3**: a Seeed XIAO ESP32-C3 on a home-etched carrier, switching four
brushed vibration motors through D4184 MOSFETs. USB 5 V, no battery.

![Exploded view: lid, board, base](docs/images/pulse-c3-enclosure-exploded.png)

[![Pulse C3 schematic](docs/images/pulse-c3-schematic.png)](docs/images/pulse-c3-schematic.pdf)

- [`hardware/`](hardware/) — KiCad project, printable enclosure, etch artwork
- [`firmware/`](firmware/) — standalone ESP-IDF firmware, no OpenIris dependency.
  Endpoint names come from the channel table in
  [`firmware/src/motors.c`](firmware/src/motors.c)

## Running

```sh
pnpm install
pnpm tauri build      # binary in src-tauri/target/release
```

```sh
hapticsextended --headless    # no window, logs next to the settings file
```

Start the daemon once and open the GUI only when you want to change something — it
**attaches** to the running instance over a loopback control API on `127.0.0.1:9430`
instead of starting a second OSC listener, so the haptics keep running when you close
the window. `--help` lists every option.

**OSCQuery** is on by default: rather than claiming port 9001, which only one app can
own, the app asks the OS for a free port and advertises it to VRChat over mDNS. That
is what lets it run alongside face trackers and other OSC apps. It needs OSC enabled
in VRChat, on the same machine. If the advert cannot start it falls back to the fixed
`port` and says so. Turn the toggle off to always use the fixed port.

## NixOS

The flake exposes the app and a `services.hapticsextended` module that runs it
headless as a user service:

```nix
inputs.hapticsextended.url = "github:MagicBOTAlex/HapticsExtended";
```
