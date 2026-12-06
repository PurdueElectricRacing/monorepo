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
#include "utils/clamp.h"
#include "lv_soc_params.h"
#include "main.h"
#include "can_library/generated/PDU.h"

soc_ukf_t lv_soc_ukf = {0};

void lv_batt_init() {
    float pack_voltage = lv_batt_adc_to_voltage(raw_adc1_values.lvbatt_vs);
    float cell_voltage = pack_voltage / LV_BATT_PACK_SERIES;
    float initial_soc = lut_lookup(&LV_SOC_OCV_TO_SOC, cell_voltage);

    vec3_t x0 = {
        initial_soc,
        0.0f,
        0.0f
    };

    SOC_UKF_init(
        &lv_soc_ukf,
        &LV_SOC_PARAMS,
        x0,
        LV_SOC_INITIAL_COVARIANCE
    );
}

static_assert(LV_BATT_TASK_PERIOD_MS == LV_SOC_PARAMS_PERIOD_MS);
static_assert(LV_BATT_ANALOG_PERIOD_MS == LV_BATT_TASK_PERIOD_MS);
static_assert(LV_SOC_PERIOD_MS == LV_BATT_TASK_PERIOD_MS);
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

    float soc_pct     = SOC_UKF_get_soc(&lv_soc_ukf) * 100.0f;
    float v1          = SOC_UKF_get_v1(&lv_soc_ukf);
    float v2          = SOC_UKF_get_v2(&lv_soc_ukf);
    float soc_std_pct = SOC_UKF_get_soc_std(&lv_soc_ukf) * 100.0f;

    CAN_SEND_lv_soc(
        (int16_t)CLAMP(soc_pct * PACK_COEFF_LV_SOC_SOC, (float)INT16_MIN, (float)INT16_MAX),
        (int16_t)CLAMP(v1 * PACK_COEFF_LV_SOC_V1, (float)INT16_MIN, (float)INT16_MAX),
        (int16_t)CLAMP(v2 * PACK_COEFF_LV_SOC_V2, (float)INT16_MIN, (float)INT16_MAX),
        (uint16_t)CLAMP(soc_std_pct * PACK_COEFF_LV_SOC_SOC_STD, 0.0f, (float)UINT16_MAX)
    );
}
