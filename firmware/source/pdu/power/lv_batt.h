/**
 * @file lv_batt.h
 * @brief LV battery voltage and current monitoring
 *
 * @author Millan Kumar (millankumar@gmail.com)
 */

#ifndef LV_BATT_H
#define LV_BATT_H

#include <stdint.h>

// 24V_VS divider: R1 = 47k (top), R2 = 3.4k (bottom)
static constexpr float LV_BATT_VS_R1_OHMS      = 47000.0f;
static constexpr float LV_BATT_VS_R2_OHMS      = 3400.0f;
static constexpr float LV_BATT_VS_DIVIDER_GAIN = LV_BATT_VS_R2_OHMS / (LV_BATT_VS_R1_OHMS + LV_BATT_VS_R2_OHMS);

// 24V_CS: 2 mOhm shunt -> INA186A3 (100 V/V, unidirectional)
static constexpr float LV_BATT_CS_SHUNT_OHMS   = 0.002f;
static constexpr float LV_BATT_CS_AMP_GAIN     = 100.0f;

static constexpr uint32_t LV_BATT_TASK_PERIOD_MS = 20;
void lv_batt_periodic(void);

#endif // LV_BATT_H
