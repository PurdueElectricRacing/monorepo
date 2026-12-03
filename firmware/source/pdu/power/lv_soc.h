/**
 * @file lv_soc.h
 * @brief LV battery state of charge estimation
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#ifndef LV_SOC_H
#define LV_SOC_H

#include <stdint.h>

static constexpr uint32_t LV_SOC_PERIOD_MS = 10;

void lv_soc_init(void);
void lv_soc_periodic(void);

#endif // LV_SOC_H
