#pragma once

#include <stdint.h>

#include "config.h"

void motors_init(void);

// strength is a percentage, 0..STRENGTH_MAX. Out-of-range values are clamped.
void motors_set_strength(int index, int strength);

void motors_all_off(void);

// -1 when no channel carries that name.
int motors_find(const char *name);

int motors_strength(int index);
uint8_t motors_duty(int index);
