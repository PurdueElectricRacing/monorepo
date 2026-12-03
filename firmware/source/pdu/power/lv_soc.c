/**
 * @file lv_soc.c
 * @brief LV battery state of charge estimation
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "lv_soc.h"

#include "lerp_lut/lerp_lut.h"
#include "linear_algebra/linear_algebra.h"
#include "soc_ukf/soc_ukf.h"
#include "main.h"
#include "lv_batt.h"

soc_ukf_t lv_soc_ukf = {0};

// todo a shared home with ABOX
static constexpr size_t OCV_TO_SOC_SIZE = 11;
static const lut_entry_t OCV_TO_SOC_ENTRIES[OCV_TO_SOC_SIZE] = {
    {2.811f, 0.0f},
    {3.096f, 0.1f},
    {3.286f, 0.2f},
    {3.439f, 0.3f},
    {3.570f, 0.4f},
    {3.690f, 0.5f},
    {3.829f, 0.6f},
    {3.906f, 0.7f},
    {4.040f, 0.8f},
    {4.085f, 0.9f},
    {4.171f, 1.0f},
};
LERP_LUT_INIT(OCV_TO_SOC, OCV_TO_SOC_ENTRIES, OCV_TO_SOC_SIZE);

// todo fit the real params
static constexpr soc_ukf_params_t LV_PARAMS = {
    .ecm = {
        .r0   = 0.015f,
        .r1   = 0.015f,
        .r2   = 0.015f,
        .tau1 = 100.0f,
        .tau2 = 1000.0f,
        .Q    = 5.0f,
    },
    .prediction_dt = (float)LV_SOC_PERIOD_MS / 1000.0f,
    .Q  = {{
        {1e-6f, 0.0f,  0.0f},
        {0.0f,  1e-6f, 0.0f},
        {0.0f,  0.0f,  1e-6f},
    }},
    .R     = 1e-3f,
    .alpha = 1.0f,
    .beta  = 2.0f,
    .kappa = 0.0f,
};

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
    float initial_soc = lut_lookup(&OCV_TO_SOC, cell_voltage);

    vec3_t x0 = {
        initial_soc,
        0.0f,
        0.0f
    };

    mat3_t P0 = {{
        {2.5e-3f, 0.0f, 0.0f},
        {0.0f, 4e-4f, 0.0f},
        {0.0f, 0.0f, 4e-4f},
    }};

    SOC_UKF_init(
        &lv_soc_ukf,
        &LV_PARAMS,
        x0,
        P0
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
