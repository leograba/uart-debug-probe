#pragma once

/* Logical order A, B, C. Only the platform maps these to physical UARTs. */
#if defined(CONFIG_SOC_ESP32S3_PROCPU) || defined(PROBE_TEST_S3)
#define LINK_COUNT      3
#define PROFILE_VERSION 2
#else
#define LINK_COUNT      2
#define PROFILE_VERSION 1
#endif
#define ENDPOINTS (2 * LINK_COUNT)
