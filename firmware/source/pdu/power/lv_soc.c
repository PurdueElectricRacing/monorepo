/**
 * @file lv_soc.c
 * @brief LV battery state of charge estimation
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "lv_soc.h"

#include "linear_algebra/linear_algebra.h"
#include "soc_ukf/soc_ukf.h"
#include "soc_ukf/soc_ukf_lv.h"
#include "main.h"
#include "lv_batt.h"

soc_ukf_t lv_soc_ukf = {0};

static_assert(LV_SOC_PERIOD_MS == SOC_UKF_LV_PERIOD_MS);

// LV pack is either 7s3p or 7s4p
static constexpr float LV_PACK_SERIES   = 7.0f;
static constexpr float LV_PACK_PARALLEL = 3.0f;

static float get_cell_current() {
    uint16_t current_raw = raw_adc3_values.lvbatt_cs;

    float pack_current = lv_batt_adc_to_current(current_raw);
    float cell_current = pack_current / LV_PACK_PARALLEL;

    return cell_current;
}

static float get_cell_voltage() {
    uint16_t voltage_raw = raw_adc1_values.lvbatt_vs;

    float pack_voltage = lv_batt_adc_to_voltage(voltage_raw);
    float cell_voltage = pack_voltage / LV_PACK_SERIES;

    return cell_voltage;
}

void lv_soc_init() {
    float cell_voltage = get_cell_voltage();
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

void lv_soc_periodic() {
    float cell_voltage = get_cell_voltage();
    float cell_current = get_cell_current();

    SOC_UKF_predict(
        &lv_soc_ukf,
        cell_current
    );

    SOC_UKF_update(
        &lv_soc_ukf,
        cell_voltage,
        cell_current
    );
}
