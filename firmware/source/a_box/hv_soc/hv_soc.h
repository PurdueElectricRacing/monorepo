/**
 * @file hv_soc.h
 * @brief HV pack state of charge estimation
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#ifndef HV_SOC_H
#define HV_SOC_H

#include <stdint.h>

#include "soc_ukf/soc_ukf_hv.h"


static constexpr uint32_t HV_SOC_PERIOD_MS = 10;
static_assert(HV_SOC_PERIOD_MS == SOC_UKF_HV_PERIOD_MS);


void hv_soc_init(void);
void hv_soc_periodic(void);

#endif // HV_SOC_H
