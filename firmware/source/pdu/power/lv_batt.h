/**
 * @file lv_batt.h
 * @brief LV battery voltage, current, and state of charge monitoring
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 * @author Irving Wang (irvingw@purdue.edu)
 */

#ifndef LV_BATT_H
#define LV_BATT_H

#include <stdint.h>

#include "main.h"
#include "can_library/generated/PDU.h"
#include "soc_ukf/soc_ukf_lv.h"


// 24V_VS divider: R1 = 47k (top), R2 = 3.4k (bottom)
static constexpr float LV_BATT_VS_R1_OHMS      = 47000.0f;
static constexpr float LV_BATT_VS_R2_OHMS      = 3400.0f;
static constexpr float LV_BATT_VS_DIVIDER_GAIN = LV_BATT_VS_R2_OHMS / (LV_BATT_VS_R1_OHMS + LV_BATT_VS_R2_OHMS);

// 24V_CS: 2 mOhm shunt -> INA186A
static constexpr float LV_BATT_CS_SHUNT_OHMS   = 0.002f;
static constexpr float LV_BATT_CS_AMP_GAIN     = 100.0f;

static constexpr float LV_BATT_MAX_VOLTAGE_V = ADC_VREF_V / LV_BATT_VS_DIVIDER_GAIN;
static constexpr float LV_BATT_MAX_CURRENT_A = ADC_VREF_V / (LV_BATT_CS_SHUNT_OHMS * LV_BATT_CS_AMP_GAIN);
static_assert(LV_BATT_MAX_VOLTAGE_V * PACK_COEFF_LV_BATT_ANALOG_VOLTAGE <= UINT16_MAX);
static_assert(LV_BATT_MAX_CURRENT_A * PACK_COEFF_LV_BATT_ANALOG_CURRENT <= UINT16_MAX);

static inline float lv_batt_adc_to_voltage(uint16_t adc_value) {
    float v_adc = (float)adc_value * (ADC_VREF_V / ADC_MAX_COUNTS);
    return v_adc / LV_BATT_VS_DIVIDER_GAIN;
}

static inline float lv_batt_adc_to_current(uint16_t adc_value) {
    float v_adc = (float)adc_value * (ADC_VREF_V / ADC_MAX_COUNTS);
    return v_adc / (LV_BATT_CS_SHUNT_OHMS * LV_BATT_CS_AMP_GAIN);
}

// TODO: account for the fact we will run 2 different LV PACK configurations (3p vs 4p)
static constexpr float LV_BATT_PACK_SERIES   = 7.0f;
static constexpr float LV_BATT_PACK_PARALLEL = 3.0f;

static constexpr uint32_t LV_BATT_TASK_PERIOD_MS = 20;
static_assert(LV_BATT_TASK_PERIOD_MS == SOC_UKF_LV_PERIOD_MS);

void lv_batt_init(void);
void lv_batt_periodic(void);

#endif // LV_BATT_H
