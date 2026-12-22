# Ai has now taken over development of this project

# Haptics Extended

OSC-driven haptics for VRChat. Inspired by [PatStrap](https://github.com/danielfvm/Patstrap),
but shares no code — and it is **not** compatible with PatStrap's ESP firmware.

The device firmware lives in [`firmware/`](firmware/): a standalone ESP-IDF project
with no OpenIris dependency. See [firmware/README.md](firmware/README.md) for the
board, wiring, endpoints and flashing.

<img src="https://github.com/user-attachments/assets/bc366839-9bb0-49f8-915a-a872a9c8c591" width="300px"/>

## Routes

A route is an OSC address in, a device URL out:

```json
{
  "src": "/avatar/parameters/pat_left",
  "dest": "http://192.168.50.55:82/Motor2",
  "mapping": { "from": {"upper": 1, "lower": 0.5}, "to": {"upper": 100, "lower": 0} }
}
```

`src` is matched against the **whole** OSC address, exactly. VRChat sends
`/avatar/parameters/<ParameterName>`, so a route that only says `/pat_left` will
never fire. Any parameter can drive a route; the name does not have to contain "pat".

`from` is the parameter range you care about, `to` is the strength sent to the device
(0–100). Values outside `from` are clamped, not extrapolated. The last strength is
repeated every 2 s, so a dropped packet cannot leave a motor stuck on.

Endpoint names come from the channel table in
[`firmware/src/motors.c`](firmware/src/motors.c) — each entry's name is its URL path.

## Testing tab

For working out where a signal stops. **Incoming** lists every OSC address arriving
(● a route matches, ○ nothing is listening). **Send a parameter** injects a real OSC
message through the running engine. **Devices** talks to each `dest` directly,
skipping OSC.

Nothing in Incoming → VRChat is not sending. ○ → the route's `src` does not match.
● but no motor → use Devices: answers Status but does not move is wiring; no answer
at all is network or power.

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
