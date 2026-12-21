# Ai has now taken over development of this project

# Haptics Extended
This project is inspired by [PatStrap](https://github.com/danielfvm/Patstrap), but does not share any code.
## NOTE: This is not compatible with PatStrap's ESP Firmware.
The device firmware now lives in this repository under [`firmware/`](firmware/) and
**no longer depends on OpenIris**. It is a standalone ESP-IDF project (PlatformIO) that
serves the same endpoints the haptic engine used to serve from inside OpenIris, so no
eye-tracking firmware is needed on a device that only drives motors.

See [firmware/README.md](firmware/README.md) for wiring, endpoints and flashing.

To add, change or remove endpoints, edit the channel table at the top of
[`firmware/src/motors.c`](firmware/src/motors.c) — each entry's name is its URL path.

The original implementation this was extracted from is still in the
[MagicBOTAlex OpenIris fork](https://github.com/MagicBOTAlex/OpenIris/tree/master/ESP/lib/src/network/HapticEngine),
and remains an option if you want haptics and eye tracking on one board.

## Routes
A route is an OSC address in, a device URL out:

```json
{
  "src": "/avatar/parameters/pat_left",
  "dest": "http://192.168.50.44:82/LeftEar",
  "mapping": { "from": {"upper": 1, "lower": 0.5}, "to": {"upper": 100, "lower": 0} }
}
```

`src` is matched **against the whole OSC address, exactly**. VRChat sends avatar parameters as
`/avatar/parameters/<ParameterName>`, so that is what a route has to say - a route that only says
`/pat_left` will never fire. There is no name filtering: any parameter can drive a route, the name does
not have to contain "pat".

`from` is the parameter range you care about, `to` is the strength range sent to the device (0-100).
Values outside `from` are clamped, not extrapolated.

The engine repeats the last strength every 2 seconds so a dropped packet cannot leave a motor stuck on,
and skips repeats in between.

## Testing screen
The **Testing** tab is for working out where a signal stops.

- **Send a parameter** feeds a real OSC message into the running engine - the same path VRChat uses - so
  matching, mapping and the device request are all exercised. The line underneath shows what the engine
  actually sent to a device, not a prediction.
- **Incoming** lists every OSC address arriving on the port, with ● for "a route matches this" and ○ for
  "nothing is listening for it". This is the quickest way to find the exact address VRChat is using;
  click one to load it into the sender, or press ＋ to create a route for it.
- **Devices** talks to each `dest` directly, skipping OSC entirely: drag the strength, or press Status to
  read the firmware's `/status` endpoint. A device that answers Status but never moves is a wiring
  problem; a device that does not answer at all is a network or power problem.

So: nothing in **Incoming** → VRChat is not sending (OSC off, or the OSCQuery advert was blocked).
Something in Incoming but ○ → the route's `src` does not match. ● but no motor → use **Devices**.

## OSCQuery (VRChat)
Enabled by default (`"useOscQuery": true` in `HapticExtendedSettings.json`, or the toggle on the settings page).

Instead of binding the well-known port 9001 - which only one app can own - Haptics Extended asks the OS for a
free UDP port and announces itself to VRChat using [OSCQuery](https://github.com/Vidvox/OSCQueryProposal):
an mDNS/Zeroconf advertisement of `_oscjson._tcp.local.` plus a tiny HTTP server that answers
`GET /?HOST_INFO` (which UDP port to send to) and `GET /` (which OSC addresses we want). No OSC data goes
over HTTP. This is what lets it run at the same time as face trackers, oscavmgr, and other OSC apps.

Requirements: OSC must be enabled in VRChat, and VRChat must be on the same machine (it always sends to
127.0.0.1 and ignores the advertised `OSC_IP`). If the advertisement cannot start - firewall, no mDNS - the
app falls back to binding the fixed `port` and says so in the UI.

Turn the toggle off to go back to the old fixed-port behaviour (then set VRChat's OSC output port yourself).

## Headless / daemon mode
The OSC listener, the routing and the HTTP requests to your devices all live in Rust, so they do not
need a window. Run it as a daemon with:

```
hapticsextended --headless
```

It keeps running with no UI, and logs to `HapticsExtended.log` next to the settings file
(`--log <path>` to put it elsewhere). On Windows the release build has no console, so that log file is
the only output you get.

### Attaching the GUI to a running daemon
Every instance - daemon or GUI - serves a small control API on `127.0.0.1:9430` (`controlPort` in the
settings). When you start the app and something is already running there, it **attaches to it** instead of
starting a second OSC listener: the settings you see and edit are the daemon's, saving pushes the change
into the daemon straight away (routes apply live, port changes need a restart), and the activity readout
is streamed from it. The settings page shows which of the two you are looking at.

So the normal flow is: start the daemon once, open the GUI whenever you want to change something, close
the GUI again - the haptics keep running.

A second `--headless` refuses to start and tells you the pid of the one that is already running.

### Options
```
--headless              Run without a window, as a daemon
--settings <PATH>       Settings file (default: ./HapticExtendedSettings.json)
--control-port <PORT>   Port of the local control API (default: from settings, else 9430)
--no-control            Do not expose the control API (cannot be attached to)
--standalone            Do not attach to an instance that is already running
--log <PATH>            Append log output to a file
-h, --help / -V, --version
```

### Control API
Loopback only, and it rejects requests that carry an `Origin` header so a web page cannot drive it.

```
GET  /api/status      what is running (pid, OSC port, OSCQuery port, route count)
GET  /api/settings    current settings
PUT  /api/settings    apply + save, answers {"restartRequired": bool}
GET  /api/events      server-sent events: OSC messages and haptic requests
```

### Memory use
A headless daemon measured on Linux: ~12 MB of its own (private) memory, ~54 MB RSS, 7 threads. The
difference is shared library pages - the daemon is the same binary as the GUI, so the dynamic linker
still maps WebKit/GTK even though no window is opened. Those pages are shared and read-only. It also
means the daemon currently needs the GUI libraries present on the machine to start at all.

<img src="https://github.com/user-attachments/assets/bc366839-9bb0-49f8-915a-a872a9c8c591" width="300px"/>

## Building
This should work for both Windows and Linux. But Linux is untested. 
```
pnpm install
pnpm tauri build
```
The builded .exe should be in `.\HapticsExtended\src-tauri\target\release`

The device firmware is a separate PlatformIO project:
```
cd firmware
cp src/credentials.h.example src/credentials.h   # fill in SSID/password
pio run -t upload
```
