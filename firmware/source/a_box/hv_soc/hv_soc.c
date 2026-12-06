/**
 * @file hv_soc.c
 * @brief HV pack state of charge estimation
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "hv_soc.h"

#include "can_library/generated/A_BOX.h"
#include "linear_algebra/linear_algebra.h"
#include "soc_ukf/soc_ukf.h"
#include "utils/clamp.h"
#include "hv_soc_params.h"
#include "main.h"
#include "telemetry.h"

soc_ukf_t soc_ukf = {0};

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
    float initial_soc = lut_lookup(&HV_SOC_OCV_TO_SOC, cell_voltage);

    vec3_t x0 = {
        initial_soc,
        0.0f,
        0.0f
    };

    SOC_UKF_init(
        &soc_ukf,
        &HV_SOC_PARAMS,
        x0,
        HV_SOC_INITIAL_COVARIANCE
    );
}

static_assert(HV_SOC_TASK_PERIOD_MS == HV_SOC_PARAMS_PERIOD_MS);
static_assert(HV_SOC_PERIOD_MS == HV_SOC_TASK_PERIOD_MS);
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

    float soc_pct     = SOC_UKF_get_soc(&soc_ukf) * 100.0f;
    float v1          = SOC_UKF_get_v1(&soc_ukf);
    float v2          = SOC_UKF_get_v2(&soc_ukf);
    float soc_std_pct = SOC_UKF_get_soc_std(&soc_ukf) * 100.0f;

    CAN_SEND_hv_soc(
        (int16_t)CLAMP(soc_pct * PACK_COEFF_HV_SOC_SOC, (float)INT16_MIN, (float)INT16_MAX),
        (int16_t)CLAMP(v1 * PACK_COEFF_HV_SOC_V1, (float)INT16_MIN, (float)INT16_MAX),
        (int16_t)CLAMP(v2 * PACK_COEFF_HV_SOC_V2, (float)INT16_MIN, (float)INT16_MAX),
        (uint16_t)CLAMP(soc_std_pct * PACK_COEFF_HV_SOC_SOC_STD, 0.0f, (float)UINT16_MAX)
    );
}