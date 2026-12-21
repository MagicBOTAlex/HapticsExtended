// HTTP API, extracted from OpenIris' HapticEngine.hpp.
//
// Endpoint shape is kept identical so existing route destinations work:
//   GET     /ping          -> "pong"
//   GET     /              -> "Haptic engine is running"
//   OPTIONS /*             -> CORS preflight
//   POST    /<channel>     -> {"strength": <0..100>} -> "OK"
//
// Deviations from the original, all deliberate:
//   * The OPTIONS handler is registered after httpd_start(). The original
//     registered it against an uninitialised handle before the server existed,
//     so it never took effect.
//   * uri_match_fn is set to the wildcard matcher. Without it "/*" matches only
//     the literal two-character URI, which is what the original did.
//   * httpd_req_recv() is looped. A single call can return a partial body.
//   * ctrl_port is left at its default. The original set it to 82 as well,
//     which needlessly collides with the configured server port.
#include "api.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "config.h"
#include "esp_http_server.h"
#include "esp_log.h"
#include "motors.h"

static const char *TAG = "api";
static httpd_handle_t server;

#define MAX_BODY 512

// Pulls one numeric field out of a JSON object.
//
// Deliberately not a JSON parser. ESP-IDF 6 dropped cJSON from its core
// components (it is a network-fetched managed component there), and the only
// producer of these bodies is Haptics Extended's serde_json, which always emits
// {"strength":<number>}. Anything more structured would be carrying a
// dependency for one integer. It does not handle nested objects, escapes or a
// key of the same name appearing inside a string value.
static bool json_number_field(const char *body, const char *key, int *out) {
    char pattern[32];
    snprintf(pattern, sizeof(pattern), "\"%s\"", key);

    const char *p = strstr(body, pattern);
    if (p == NULL) {
        return false;
    }
    p += strlen(pattern);

    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
        p++;
    }
    if (*p != ':') {
        return false;
    }
    p++;
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
        p++;
    }

    char *end = NULL;
    const double value = strtod(p, &end);
    if (end == p) {
        return false;
    }
    *out = (int)value;
    return true;
}

static void set_cors(httpd_req_t *req) {
    // Matches the original: the Tauri dev server's origin.
    httpd_resp_set_hdr(req, "Access-Control-Allow-Origin", "http://localhost:1420");
    httpd_resp_set_hdr(req, "Access-Control-Allow-Methods", "GET, POST, OPTIONS");
    httpd_resp_set_hdr(req, "Access-Control-Allow-Headers", "Content-Type");
}

static esp_err_t ping_handler(httpd_req_t *req) {
    set_cors(req);
    return httpd_resp_send(req, "pong", HTTPD_RESP_USE_STRLEN);
}

static esp_err_t root_handler(httpd_req_t *req) {
    set_cors(req);
    return httpd_resp_send(req, "Haptic engine is running",
                           HTTPD_RESP_USE_STRLEN);
}

static esp_err_t cors_handler(httpd_req_t *req) {
    set_cors(req);
    return httpd_resp_send(req, NULL, 0);
}

// Not in the original. Reports what every channel is doing, which is the
// quickest way to tell a dead motor from a route that never arrives.
static esp_err_t status_handler(httpd_req_t *req) {
    set_cors(req);

    char body[512];
    int n = snprintf(body, sizeof(body), "{\"channels\":[");
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT && n < (int)sizeof(body); i++) {
        n += snprintf(body + n, sizeof(body) - n,
                      "%s{\"name\":\"%s\",\"gpio\":%d,\"strength\":%d,"
                      "\"duty\":%u}",
                      i ? "," : "", HAPTIC_CHANNELS[i].name,
                      HAPTIC_CHANNELS[i].gpio, motors_strength((int)i),
                      (unsigned)motors_duty((int)i));
    }
    if (n < (int)sizeof(body)) {
        snprintf(body + n, sizeof(body) - n,
                 "],\"failsafeMs\":%d,\"dutyCap\":%d}", FAILSAFE_MS,
                 MOTOR_DUTY_CAP);
    }

    httpd_resp_set_type(req, "application/json");
    return httpd_resp_send(req, body, HTTPD_RESP_USE_STRLEN);
}

static esp_err_t instance_handler(httpd_req_t *req) {
    const int index = (int)(intptr_t)req->user_ctx;
    set_cors(req);

    const int len = req->content_len;
    if (len <= 0 || len > MAX_BODY) {
        httpd_resp_set_status(req, "400 Bad Request");
        return httpd_resp_send(req, "Bad body length", HTTPD_RESP_USE_STRLEN);
    }

    char body[MAX_BODY + 1];
    int received = 0;
    while (received < len) {
        const int ret = httpd_req_recv(req, body + received, len - received);
        if (ret == HTTPD_SOCK_ERR_TIMEOUT) {
            continue;
        }
        if (ret <= 0) {
            httpd_resp_send_500(req);
            return ESP_FAIL;
        }
        received += ret;
    }
    body[received] = '\0';

    int strength = 0;
    if (!json_number_field(body, "strength", &strength)) {
        httpd_resp_set_status(req, "400 Bad Request");
        return httpd_resp_send(req, "Missing 'strength'", HTTPD_RESP_USE_STRLEN);
    }

    motors_set_strength(index, strength);
    return httpd_resp_send(req, "OK", HTTPD_RESP_USE_STRLEN);
}

esp_err_t api_start(void) {
    httpd_config_t conf = HTTPD_DEFAULT_CONFIG();
    conf.server_port = HTTP_PORT;
    conf.max_uri_handlers = (uint16_t)(HAPTIC_CHANNEL_COUNT + 8);
    conf.uri_match_fn = httpd_uri_match_wildcard;
    conf.lru_purge_enable = true;

    const esp_err_t err = httpd_start(&server, &conf);
    if (err != ESP_OK) {
        ESP_LOGE(TAG, "httpd_start failed: %s", esp_err_to_name(err));
        return err;
    }

    // Channel endpoints first: "/<name>" must win over the "/*" wildcard, and
    // the matcher checks handlers in registration order.
    static char paths[16][32];
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT && i < 16; i++) {
        snprintf(paths[i], sizeof(paths[i]), "/%s", HAPTIC_CHANNELS[i].name);
        httpd_uri_t uri = {
            .uri = paths[i],
            .method = HTTP_POST,
            .handler = instance_handler,
            .user_ctx = (void *)(intptr_t)i,
        };
        ESP_ERROR_CHECK(httpd_register_uri_handler(server, &uri));
        ESP_LOGI(TAG, "haptic instance \"%s\" on port %d at \"%s\"",
                 HAPTIC_CHANNELS[i].name, HTTP_PORT, paths[i]);
    }

    httpd_uri_t ping = {.uri = "/ping",
                        .method = HTTP_GET,
                        .handler = ping_handler,
                        .user_ctx = NULL};
    httpd_uri_t root = {.uri = "/",
                        .method = HTTP_GET,
                        .handler = root_handler,
                        .user_ctx = NULL};
    httpd_uri_t status = {.uri = "/status",
                          .method = HTTP_GET,
                          .handler = status_handler,
                          .user_ctx = NULL};
    httpd_uri_t cors = {.uri = "/*",
                        .method = HTTP_OPTIONS,
                        .handler = cors_handler,
                        .user_ctx = NULL};

    ESP_ERROR_CHECK(httpd_register_uri_handler(server, &ping));
    ESP_ERROR_CHECK(httpd_register_uri_handler(server, &root));
    ESP_ERROR_CHECK(httpd_register_uri_handler(server, &status));
    ESP_ERROR_CHECK(httpd_register_uri_handler(server, &cors));

    ESP_LOGI(TAG, "listening on port %d", HTTP_PORT);
    return ESP_OK;
}
