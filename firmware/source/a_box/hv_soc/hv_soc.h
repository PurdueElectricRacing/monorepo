/**
 * @file hv_soc.h
 * @brief HV pack state of charge estimation
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#ifndef HV_SOC_H
#define HV_SOC_H

#include <stdint.h>

#include "hv_soc_params.h"


static constexpr uint32_t HV_SOC_TASK_PERIOD_MS = 10;
static_assert(HV_SOC_TASK_PERIOD_MS == HV_SOC_PARAMS_PERIOD_MS);


void hv_soc_init(void);
void hv_soc_periodic(void);

#endif // HV_SOC_H
