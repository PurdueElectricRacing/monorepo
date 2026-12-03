/**
 * @file hv_soc.c
 * @brief HV pack state of charge estimation
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "hv_soc.h"

#include "linear_algebra/linear_algebra.h"
#include "soc_ukf/soc_ukf.h"
#include "soc_ukf/soc_ukf_hv.h"
#include "main.h"
#include "telemetry.h"

soc_ukf_t soc_ukf = {0};

static_assert(HV_SOC_PERIOD_MS == SOC_UKF_HV_PERIOD_MS);

static float get_cell_current() {
    static constexpr float PACK_PARALLEL = 2.0f;

    uint16_t current_raw = adc1_dma_buffer.isense_raw;
    
    float pack_current = isense_to_current(current_raw);
    float cell_current = pack_current / (float)PACK_PARALLEL;

    return cell_current;
}

static float get_cell_voltage() {
    static constexpr float PACK_SERIES = 145.0f;

    // todo update off BMS
    uint16_t voltage_raw = adc1_dma_buffer.vbatt_raw;

    float pack_voltage = vbatt_to_voltage(voltage_raw);
    float cell_voltage = pack_voltage / (float)PACK_SERIES;

    return cell_voltage;
}

void hv_soc_init() {
    float cell_voltage = get_cell_voltage();
    float initial_soc = lut_lookup(&SOC_UKF_HV_OCV_TO_SOC, cell_voltage);

    vec3_t x0 = {
        initial_soc,
        0.0f,
        0.0f
    };

    SOC_UKF_init(
        &soc_ukf,
        &SOC_UKF_HV_PARAMS,
        x0,
        SOC_UKF_HV_INITIAL_COVARIANCE
    );
}

void hv_soc_periodic() {
    float cell_voltage = get_cell_voltage();
    float cell_current = get_cell_current();

    SOC_UKF_predict(
        &soc_ukf,
        cell_current
    );

    SOC_UKF_update(
        &soc_ukf,
        cell_voltage,
        cell_current
    );
}