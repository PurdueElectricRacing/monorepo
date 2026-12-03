/**
 * @file lv_batt.c
 * @brief LV battery voltage and current monitoring
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "lv_batt.h"
#include "main.h"
#include "can_library/generated/PDU.h"

static_assert(LV_BATT_ANALOG_PERIOD_MS == LV_BATT_TASK_PERIOD_MS);
void lv_batt_periodic() {
    float voltage_v = lv_batt_adc_to_voltage(raw_adc1_values.lvbatt_vs);
    float current_a = lv_batt_adc_to_current(raw_adc3_values.lvbatt_cs);

    CAN_SEND_lv_batt_analog(
        (uint16_t)(voltage_v * PACK_COEFF_LV_BATT_ANALOG_VOLTAGE),
        (uint16_t)(current_a * PACK_COEFF_LV_BATT_ANALOG_CURRENT)
    );
}
