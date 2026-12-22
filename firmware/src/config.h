// Build-time configuration.
//
// Extracted from OpenIris' HapticEngine (MagicBOTAlex fork,
// ESP/lib/src/network/HapticEngine/). The wire behaviour is deliberately
// identical so existing HapticExtendedSettings.json route destinations keep
// working against this firmware.
#pragma once

#include <stddef.h>

// HTTP port. The original hard-coded 82, and the example settings in this repo
// point at http://<ip>:82/<name>.
#define HTTP_PORT 82

// Strength is a PERCENTAGE, 0..100, as in the original HapticInstance:
//   map(strength, 0, 100, 0, 255) -> analogWrite()
// Haptics Extended clamps to 0..255 on its side, so values above 100 can
// arrive; they are clamped here rather than wrapping the duty register.
#define STRENGTH_MAX 100

// PWM. The original used Arduino analogWrite(), which is ~1 kHz on ESP32 and
// audibly whines. 16 kHz keeps it above the audible band; drop this toward
// 1000 if you want to reproduce the original's feel exactly.
#define PWM_FREQ_HZ 16000

// Hard ceiling on the 8-bit duty, applied after the percentage mapping.
// 255 reproduces the original (no cap). Lower it if the motor rail is higher
// than the motors' rating -- e.g. 3 V motors on a 5 V rail want ~153 (60 %).
#define MOTOR_DUTY_CAP 255

// Zero a channel if nothing has refreshed it for this long. Haptics Extended
// repeats each value every 2 s (KEEPALIVE in engine.rs), so 5 s leaves margin
// while still stopping the motors if the app or the network dies.
//
// The original had no such timeout: a crash left the motors running. Set to 0
// to restore that behaviour.
#define FAILSAFE_MS 5000

// One entry per motor. `name` becomes the POST endpoint, so "RightEar" serves
// POST /RightEar -- keep the names matching your routes' `dest` URLs.
//
// The original hard-coded GPIO 2/3/4/5 with names RightEar, LeftEar, None1,
// None2 for its board. These GPIOs are the XIAO ESP32-C3 wiring: D10, D7, D5,
// D4. Note GPIO20 is UART0 RX, which is why the console is moved to USB
// Serial/JTAG in sdkconfig.defaults.
typedef struct {
    const char *name;
    int gpio;
} haptic_channel_cfg_t;

extern const haptic_channel_cfg_t HAPTIC_CHANNELS[];
extern const size_t HAPTIC_CHANNEL_COUNT;
