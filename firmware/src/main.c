// Haptics Extended -- standalone haptic device firmware.
//
// Extracted from the HapticEngine that used to live inside OpenIris, so a
// haptics device no longer has to run an eye-tracking firmware. Haptics
// Extended POSTs {"strength": 0..100} to http://<device>:82/<channel>; this
// serves those endpoints and drives one PWM channel per motor.
#include "api.h"
#include "esp_log.h"
#include "motors.h"
#include "net.h"
#include "nvs_flash.h"

static const char *TAG = "main";

void app_main(void) {
    esp_err_t err = nvs_flash_init();
    if (err == ESP_ERR_NVS_NO_FREE_PAGES ||
        err == ESP_ERR_NVS_NEW_VERSION_FOUND) {
        ESP_ERROR_CHECK(nvs_flash_erase());
        err = nvs_flash_init();
    }
    ESP_ERROR_CHECK(err);

    // Before the network exists, so nothing can be commanded on while the
    // outputs are still unconfigured.
    motors_init();

    net_start();
    if (!net_wait_for_ip(30000)) {
        // Not fatal: the event handler keeps retrying, and the server can start
        // as soon as an address arrives. Starting httpd now would fail to bind.
        ESP_LOGW(TAG, "no address after 30 s, still retrying");
        net_wait_for_ip(-1);
    }

    ESP_ERROR_CHECK(api_start());
    ESP_LOGI(TAG, "haptic engine is running");
}
