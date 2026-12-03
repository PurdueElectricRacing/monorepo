/**
 * @file lv_batt.c
 * @brief LV battery voltage, current, and state of charge monitoring
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "lv_batt.h"

#include "linear_algebra/linear_algebra.h"
#include "soc_ukf/soc_ukf.h"
#include "soc_ukf/soc_ukf_lv.h"
#include "main.h"
#include "can_library/generated/PDU.h"

soc_ukf_t lv_soc_ukf = {0};

void lv_batt_init() {
    float pack_voltage = lv_batt_adc_to_voltage(raw_adc1_values.lvbatt_vs);
    float cell_voltage = pack_voltage / LV_BATT_PACK_SERIES;
    float initial_soc = lut_lookup(&SOC_UKF_LV_OCV_TO_SOC, cell_voltage);

    vec3_t x0 = {
        initial_soc,
        0.0f,
        0.0f
    };

    SOC_UKF_init(
        &lv_soc_ukf,
        &SOC_UKF_LV_PARAMS,
        x0,
        SOC_UKF_LV_INITIAL_COVARIANCE
    );
}

static_assert(LV_BATT_ANALOG_PERIOD_MS == LV_BATT_TASK_PERIOD_MS);
void lv_batt_periodic() {
    float pack_voltage = lv_batt_adc_to_voltage(raw_adc1_values.lvbatt_vs);
    float pack_current = lv_batt_adc_to_current(raw_adc3_values.lvbatt_cs);

    float cell_voltage = pack_voltage / LV_BATT_PACK_SERIES;
    float cell_current = pack_current / LV_BATT_PACK_PARALLEL;

    SOC_UKF_predict(
        &lv_soc_ukf,
        cell_current
    );

    SOC_UKF_update(
        &lv_soc_ukf,
        cell_voltage,
        cell_current
    );

    CAN_SEND_lv_batt_analog(
        (uint16_t)(pack_voltage * PACK_COEFF_LV_BATT_ANALOG_VOLTAGE),
        (uint16_t)(pack_current * PACK_COEFF_LV_BATT_ANALOG_CURRENT)
    );
}
