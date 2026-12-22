#include "motors.h"

#include <string.h>

#include "config.h"
#include "driver/gpio.h"
#include "driver/ledc.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"

static const char *TAG = "motors";

// ---------------------------------------------------------------------------
// Channel table. Edit this to match your wiring; `name` is also the endpoint.
// ---------------------------------------------------------------------------
// Named by port number as printed on the lid, 1..4 from left to right. The KiCad
// files number the two middle channels the other way round: port 2 is Q3/J3 and
// port 3 is Q2/J2. No semantic aliases: an endpoint addresses a motor
// directly, and what that motor means is decided by the route that targets it.
const haptic_channel_cfg_t HAPTIC_CHANNELS[] = {
    {"Motor1", 10},  // XIAO D10 -> Q1
    {"Motor2", 20},  // XIAO D7  -> Q3  (also UART0 RX, console is on USB)
    {"Motor3", 7},   // XIAO D5  -> Q2
    {"Motor4", 6},   // XIAO D4  -> Q4
};
const size_t HAPTIC_CHANNEL_COUNT =
    sizeof(HAPTIC_CHANNELS) / sizeof(HAPTIC_CHANNELS[0]);

typedef struct {
    int strength;        // last requested percentage
    uint8_t duty;        // what the LEDC register actually holds
    int64_t updated_us;  // esp_timer_get_time() of the last request
} channel_state_t;

static channel_state_t state[sizeof(HAPTIC_CHANNELS) /
                             sizeof(HAPTIC_CHANNELS[0])];
static SemaphoreHandle_t lock;
static esp_timer_handle_t failsafe_timer;

static uint8_t duty_for(int strength) {
    if (strength < 0) {
        strength = 0;
    }
    if (strength > STRENGTH_MAX) {
        strength = STRENGTH_MAX;
    }
    // Same mapping as the original: map(strength, 0, 100, 0, 255).
    int duty = (strength * 255) / STRENGTH_MAX;
    if (duty > MOTOR_DUTY_CAP) {
        duty = MOTOR_DUTY_CAP;
    }
    return (uint8_t)duty;
}

static void write_duty(int index, uint8_t duty) {
    ledc_set_duty(LEDC_LOW_SPEED_MODE, (ledc_channel_t)index, duty);
    ledc_update_duty(LEDC_LOW_SPEED_MODE, (ledc_channel_t)index);
    state[index].duty = duty;
}

static void failsafe_tick(void *arg) {
    (void)arg;
    const int64_t now = esp_timer_get_time();

    xSemaphoreTake(lock, portMAX_DELAY);
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        if (state[i].duty == 0) {
            continue;
        }
        if ((now - state[i].updated_us) > ((int64_t)FAILSAFE_MS * 1000)) {
            ESP_LOGW(TAG, "%s: no update for %d ms, stopping",
                     HAPTIC_CHANNELS[i].name, FAILSAFE_MS);
            state[i].strength = 0;
            write_duty((int)i, 0);
        }
    }
    xSemaphoreGive(lock);
}

void motors_init(void) {
    lock = xSemaphoreCreateMutex();

    // Hold every gate down before the PWM peripheral is configured, so a reset
    // cannot leave a motor running.
    uint64_t mask = 0;
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        mask |= (1ULL << HAPTIC_CHANNELS[i].gpio);
    }
    gpio_config_t io = {
        .pin_bit_mask = mask,
        .mode = GPIO_MODE_OUTPUT,
        .pull_up_en = GPIO_PULLUP_DISABLE,
        .pull_down_en = GPIO_PULLDOWN_DISABLE,
        .intr_type = GPIO_INTR_DISABLE,
    };
    ESP_ERROR_CHECK(gpio_config(&io));
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        gpio_set_level(HAPTIC_CHANNELS[i].gpio, 0);
    }

    ledc_timer_config_t timer = {
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .duty_resolution = LEDC_TIMER_8_BIT,
        .timer_num = LEDC_TIMER_0,
        .freq_hz = PWM_FREQ_HZ,
        .clk_cfg = LEDC_AUTO_CLK,
    };
    ESP_ERROR_CHECK(ledc_timer_config(&timer));

    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        ledc_channel_config_t ch = {
            .gpio_num = HAPTIC_CHANNELS[i].gpio,
            .speed_mode = LEDC_LOW_SPEED_MODE,
            .channel = (ledc_channel_t)i,
            .timer_sel = LEDC_TIMER_0,
            .duty = 0,
            .hpoint = 0,
            .intr_type = LEDC_INTR_DISABLE,
        };
        ESP_ERROR_CHECK(ledc_channel_config(&ch));
        state[i].strength = 0;
        state[i].duty = 0;
        state[i].updated_us = esp_timer_get_time();
        ESP_LOGI(TAG, "channel %d \"%s\" on GPIO %d", (int)i,
                 HAPTIC_CHANNELS[i].name, HAPTIC_CHANNELS[i].gpio);
    }

#if FAILSAFE_MS > 0
    const esp_timer_create_args_t args = {
        .callback = failsafe_tick,
        .name = "haptic_failsafe",
    };
    ESP_ERROR_CHECK(esp_timer_create(&args, &failsafe_timer));
    ESP_ERROR_CHECK(esp_timer_start_periodic(failsafe_timer, 1000 * 1000));
#else
    (void)failsafe_timer;
    (void)failsafe_tick;
#endif
}

void motors_set_strength(int index, int strength) {
    if (index < 0 || (size_t)index >= HAPTIC_CHANNEL_COUNT) {
        return;
    }
    const uint8_t duty = duty_for(strength);

    xSemaphoreTake(lock, portMAX_DELAY);
    state[index].strength = strength;
    state[index].updated_us = esp_timer_get_time();
    write_duty(index, duty);
    xSemaphoreGive(lock);

    ESP_LOGI(TAG, "%s: strength %d -> duty %u", HAPTIC_CHANNELS[index].name,
             strength, (unsigned)duty);
}

void motors_all_off(void) {
    xSemaphoreTake(lock, portMAX_DELAY);
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        state[i].strength = 0;
        write_duty((int)i, 0);
    }
    xSemaphoreGive(lock);
}

int motors_find(const char *name) {
    for (size_t i = 0; i < HAPTIC_CHANNEL_COUNT; i++) {
        if (strcmp(HAPTIC_CHANNELS[i].name, name) == 0) {
            return (int)i;
        }
    }
    return -1;
}

int motors_strength(int index) {
    if (index < 0 || (size_t)index >= HAPTIC_CHANNEL_COUNT) {
        return 0;
    }
    return state[index].strength;
}

uint8_t motors_duty(int index) {
    if (index < 0 || (size_t)index >= HAPTIC_CHANNEL_COUNT) {
        return 0;
    }
    return state[index].duty;
}
