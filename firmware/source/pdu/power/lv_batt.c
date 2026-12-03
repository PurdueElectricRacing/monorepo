/**
 * @file lv_batt.c
 * @brief LV battery voltage and current monitoring
 *
 * @author Millan Kumar (millankumar@gmail.com)
 */

#include "lv_batt.h"
#include "main.h"
#include "switch.h"
#include "can_library/generated/PDU.h"

static float adc_to_voltage_v(uint16_t adc_value) {
    float v_adc = (float)adc_value * (ADC_VREF_V / ADC_MAX_COUNTS);
    return v_adc / LV_BATT_VS_DIVIDER_GAIN;
}

static float adc_to_current_a(uint16_t adc_value) {
    float v_adc = (float)adc_value * (ADC_VREF_V / ADC_MAX_COUNTS);
    return v_adc / (LV_BATT_CS_SHUNT_OHMS * LV_BATT_CS_AMP_GAIN);
}

// ADC full scale must fit in the CAN signals without overflow
static constexpr float LV_BATT_MAX_VOLTAGE_V = ADC_VREF_V / LV_BATT_VS_DIVIDER_GAIN;
static constexpr float LV_BATT_MAX_CURRENT_A = ADC_VREF_V / (LV_BATT_CS_SHUNT_OHMS * LV_BATT_CS_AMP_GAIN);
static_assert(LV_BATT_MAX_VOLTAGE_V * PACK_COEFF_LV_BATT_ANALOG_VOLTAGE <= UINT16_MAX);
static_assert(LV_BATT_MAX_CURRENT_A * PACK_COEFF_LV_BATT_ANALOG_CURRENT <= UINT16_MAX);

static_assert(LV_BATT_ANALOG_PERIOD_MS == LV_BATT_TASK_PERIOD_MS);
void lv_batt_periodic() {
    float voltage_v = adc_to_voltage_v(raw_adc1_values.lvbatt_vs);
    float current_a = adc_to_current_a(raw_adc3_values.lvbatt_cs);

    CAN_SEND_lv_batt_analog(
        (uint16_t)(voltage_v * PACK_COEFF_LV_BATT_ANALOG_VOLTAGE),
        (uint16_t)(current_a * PACK_COEFF_LV_BATT_ANALOG_CURRENT)
    );
}
