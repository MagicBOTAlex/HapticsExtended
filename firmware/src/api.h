#pragma once

#include "esp_err.h"

// Starts the HTTP server. Call after the network is up.
esp_err_t api_start(void);
