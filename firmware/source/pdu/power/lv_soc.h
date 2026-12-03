/**
 * @file lv_soc.h
 * @brief LV battery state of charge estimation
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#ifndef LV_SOC_H
#define LV_SOC_H

#include <stdint.h>

#include "soc_ukf/soc_ukf_lv.h"


static constexpr uint32_t LV_SOC_PERIOD_MS = 10;
static_assert(LV_SOC_PERIOD_MS == SOC_UKF_LV_PERIOD_MS);


void lv_soc_init(void);
void lv_soc_periodic(void);

#endif // LV_SOC_H
