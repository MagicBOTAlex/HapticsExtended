#include "net.h"

#include <string.h>

#include "credentials.h"
#include "esp_event.h"
#include "esp_log.h"
#include "esp_netif.h"
#include "esp_wifi.h"
#include "freertos/FreeRTOS.h"
#include "freertos/event_groups.h"
#include "motors.h"

static const char *TAG = "net";

#define BIT_GOT_IP BIT0

static EventGroupHandle_t events;
static esp_netif_t *netif;

static void on_event(void *arg, esp_event_base_t base, int32_t id, void *data) {
    (void)arg;

    if (base == WIFI_EVENT && id == WIFI_EVENT_STA_START) {
        esp_wifi_connect();
        return;
    }

    if (base == WIFI_EVENT && id == WIFI_EVENT_STA_DISCONNECTED) {
        // Stop the motors on link loss. Haptics Extended cannot reach us to
        // wind them down, and the failsafe timeout would otherwise be the only
        // thing between a dropped connection and a motor left running.
        motors_all_off();
        xEventGroupClearBits(events, BIT_GOT_IP);
        ESP_LOGW(TAG, "disconnected, motors stopped, retrying");
        esp_wifi_connect();
        return;
    }

    if (base == IP_EVENT && id == IP_EVENT_STA_GOT_IP) {
        const ip_event_got_ip_t *event = (const ip_event_got_ip_t *)data;
        ESP_LOGI(TAG, "connected, address " IPSTR, IP2STR(&event->ip_info.ip));
        ESP_LOGI(TAG, "routes should point at http://" IPSTR ":%d/<name>",
                 IP2STR(&event->ip_info.ip), HTTP_PORT);
        xEventGroupSetBits(events, BIT_GOT_IP);
    }
}

void net_start(void) {
    events = xEventGroupCreate();

    ESP_ERROR_CHECK(esp_netif_init());
    ESP_ERROR_CHECK(esp_event_loop_create_default());
    netif = esp_netif_create_default_wifi_sta();

#ifdef WIFI_STATIC_IP
    // A fixed address keeps the `dest` URLs in HapticExtendedSettings.json
    // valid across reboots.
    esp_netif_dhcpc_stop(netif);
    esp_netif_ip_info_t ip = {0};
    ip.ip.addr = esp_ip4addr_aton(WIFI_STATIC_IP);
    ip.gw.addr = esp_ip4addr_aton(WIFI_STATIC_GATEWAY);
    ip.netmask.addr = esp_ip4addr_aton(WIFI_STATIC_NETMASK);
    ESP_ERROR_CHECK(esp_netif_set_ip_info(netif, &ip));
    ESP_LOGI(TAG, "using static address %s", WIFI_STATIC_IP);
#endif

    wifi_init_config_t init = WIFI_INIT_CONFIG_DEFAULT();
    ESP_ERROR_CHECK(esp_wifi_init(&init));

    ESP_ERROR_CHECK(esp_event_handler_instance_register(
        WIFI_EVENT, ESP_EVENT_ANY_ID, &on_event, NULL, NULL));
    ESP_ERROR_CHECK(esp_event_handler_instance_register(
        IP_EVENT, IP_EVENT_STA_GOT_IP, &on_event, NULL, NULL));

    wifi_config_t config = {0};
    strncpy((char *)config.sta.ssid, WIFI_SSID, sizeof(config.sta.ssid) - 1);
    strncpy((char *)config.sta.password, WIFI_PASSWORD,
            sizeof(config.sta.password) - 1);

    ESP_ERROR_CHECK(esp_wifi_set_mode(WIFI_MODE_STA));
    ESP_ERROR_CHECK(esp_wifi_set_config(WIFI_IF_STA, &config));
    // Motors draw far more than the radio saves; keeping the modem awake keeps
    // HTTP latency predictable.
    ESP_ERROR_CHECK(esp_wifi_set_ps(WIFI_PS_NONE));
    ESP_ERROR_CHECK(esp_wifi_start());

    ESP_LOGI(TAG, "connecting to \"%s\"", WIFI_SSID);
}

bool net_wait_for_ip(int timeout_ms) {
    const TickType_t ticks =
        timeout_ms < 0 ? portMAX_DELAY : pdMS_TO_TICKS(timeout_ms);
    const EventBits_t bits =
        xEventGroupWaitBits(events, BIT_GOT_IP, pdFALSE, pdTRUE, ticks);
    return (bits & BIT_GOT_IP) != 0;
}
