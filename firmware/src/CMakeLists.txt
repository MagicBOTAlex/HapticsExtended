idf_component_register(
    SRCS "main.c" "motors.c" "net.c" "api.c"
    INCLUDE_DIRS "."
    REQUIRES esp_driver_ledc esp_driver_gpio esp_http_server esp_wifi
             esp_event esp_netif nvs_flash esp_timer
)
