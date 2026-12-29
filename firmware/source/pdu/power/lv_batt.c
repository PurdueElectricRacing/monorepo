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
#include "phal_G4/adc/adc.h"
#include "can_library/generated/PDU.h"

soc_ukf_t lv_soc_ukf = {0};

void lv_batt_init() {
    float pack_voltage = lv_batt_adc_to_voltage(PHAL_ADC_read(LVBATT_VS_ADC_PERIPH, LVBATT_VS_ADC_CHANNEL));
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
    float pack_voltage = lv_batt_adc_to_voltage(PHAL_ADC_read(LVBATT_VS_ADC_PERIPH, LVBATT_VS_ADC_CHANNEL));
    float pack_current = lv_batt_adc_to_current(PHAL_ADC_read(LVBATT_CS_ADC_PERIPH, LVBATT_CS_ADC_CHANNEL));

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
    float soc_std_pct = SOC_UKF_get_soc_std(&lv_soc_ukf) * 100.0f;
    float innovation  = SOC_UKF_get_innovation(&lv_soc_ukf);
    CAN_SEND_lv_soc(
        (int16_t)CLAMP(soc_pct * PACK_COEFF_LV_SOC_SOC, INT16_MIN, INT16_MAX),
        (uint16_t)CLAMP(soc_std_pct * PACK_COEFF_LV_SOC_SOC_STD, 0, UINT16_MAX),
        (int16_t)CLAMP(innovation * PACK_COEFF_LV_SOC_INNOVATION, INT16_MIN, INT16_MAX)
    );
}
