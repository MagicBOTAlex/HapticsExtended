#pragma once

#include <stdbool.h>

#include "config.h"

void net_start(void);

// Blocks until an address is assigned. Negative timeout waits forever.
bool net_wait_for_ip(int timeout_ms);
