/**
 * @file telemetry.c
 * @brief MAIN MODULE telemetry task implementations
 * 
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "telemetry.h"

#include "can_library/generated/MAIN_MODULE.h"
#include "can_library/generated/can_version.h"
#include "bootloader/bootloader_common.h"
#include "phal_G4/adc/adc.h"
#include "utils/clamp.h"
#include "main.h"
#include "powertrain.h"

static inline float hv_adc_to_voltage(uint16_t adc_raw) {
    // Example conversion:
    // 600V actual => linearly scaled to 2v -> linearly scaled to 4v -> (2.0/3.0) divider to ~2.67v
    // Full conversion:
    // V * (1/300) * 2 * (2.0/3.0) * 4095/3.3 = ADC
    // V = (300) * (1/2) * (3.0/2.0) * (3.3/4095) * ADC

    static constexpr float ADC_TO_HV_VOLTAGE = 300.0f * (1.0f / 2.0f) * (3.0f / 2.0f) * (3.3f / 4095.0f);

    float voltage = adc_raw * ADC_TO_HV_VOLTAGE;

    return voltage;
}

/**
 * @brief Reports telemetry data at 50 Hz rate
 * Includes: VBATT and VMC HV voltages
 */
static_assert(VBATT_VMC_PERIOD_MS == TELEMETRY_50HZ_PERIOD_MS);
void report_telemetry_50hz(void) {
    uint16_t vbatt = (uint16_t)(hv_adc_to_voltage(PHAL_ADC_read(VBATT_ADC_PERIPH, VBATT_ADC_CHANNEL)) * PACK_COEFF_VBATT_VMC_VBATT);
    uint16_t vmc   = (uint16_t)(hv_adc_to_voltage(PHAL_ADC_read(VMC_ADC_PERIPH, VMC_ADC_CHANNEL)) * PACK_COEFF_VBATT_VMC_VMC);
    CAN_SEND_vbatt_vmc(vbatt, vmc);
}

/**
 * @brief Reports telemetry data at 8 Hz rate
 * Includes: Pack thermal summary forwarded to the E-Meter on MCAN
 */
static_assert(E_METER_TEMPERATURE_PERIOD_MS == TELEMETRY_8HZ_PERIOD_MS);
void report_telemetry_8hz(void) {
    if (can_data.bms_temps.is_stale()) {
        return;
    }

    uint16_t max_cell_temp = (uint16_t)CLAMP(
        can_data.bms_temps.max_cell_temp * PACK_COEFF_E_METER_TEMPERATURE_MAX_CELL_TEMP, 0.0f, (float)UINT16_MAX
    );
    uint16_t min_cell_temp = (uint16_t)CLAMP(
        can_data.bms_temps.min_cell_temp * PACK_COEFF_E_METER_TEMPERATURE_MIN_CELL_TEMP, 0.0f, (float)UINT16_MAX
    );
    uint16_t avg_cell_temp = (uint16_t)CLAMP(
        can_data.bms_temps.avg_cell_temp * PACK_COEFF_E_METER_TEMPERATURE_AVG_CELL_TEMP, 0.0f, (float)UINT16_MAX
    );

    CAN_SEND_e_meter_temperature(max_cell_temp, min_cell_temp, avg_cell_temp);
}

/**
 * @brief Reports telemetry data at 1 Hz rate
 * Includes: AMK FSM states
 */
static_assert(AMK_STATES_PERIOD_MS == TELEMETRY_1HZ_PERIOD_MS);
void report_telemetry_1hz(void) {
    CAN_SEND_amk_states(
        g_powertrain.front_right.state,
        g_powertrain.front_left.state,
        g_powertrain.rear_left.state,
        g_powertrain.rear_right.state
    );
}

/**
 * @brief Reports telemetry data at 0.2 Hz rate
 * Includes: AMK reported motor and IGBT temperatures, firmware version, CAN stats
 */
static_assert(MOTOR_TEMPS_PERIOD_MS == TELEMETRY_02HZ_PERIOD_MS);
static_assert(IGBT_TEMPS_PERIOD_MS == TELEMETRY_02HZ_PERIOD_MS);
static_assert(MAIN_VERSION_PERIOD_MS == TELEMETRY_02HZ_PERIOD_MS);
static_assert(MAIN_CAN_OVERFLOW_PERIOD_MS == TELEMETRY_02HZ_PERIOD_MS);
static_assert(MAIN_CAN_TEC_PERIOD_MS == TELEMETRY_02HZ_PERIOD_MS);
void report_telemetry_02hz(void) {
    CAN_SEND_motor_temps(
        g_powertrain.front_right.temps->AMK_MotorTemp,
        g_powertrain.front_left.temps->AMK_MotorTemp,
        g_powertrain.rear_left.temps->AMK_MotorTemp,
        g_powertrain.rear_right.temps->AMK_MotorTemp
    );

    CAN_SEND_igbt_temps(
        g_powertrain.front_right.temps->AMK_IGBTTemp,
        g_powertrain.front_left.temps->AMK_IGBTTemp,
        g_powertrain.rear_left.temps->AMK_IGBTTemp,
        g_powertrain.rear_right.temps->AMK_IGBTTemp
    );

    CAN_SEND_main_version(FIRMWARE_GIT_HASH, BL_getGitHash(), APPLICATION_BOOTLOADABLE);

    CAN_SEND_main_can_overflow(can_stats.rx_overflow, can_stats.tx_overflow);
    CAN_SEND_main_can_tec(
        PHAL_FDCAN_txErrorCounter(FDCAN1), // VCAN
        PHAL_FDCAN_txErrorCounter(FDCAN2), // MCAN
        0,                                 // CCAN
        0                                  // SCAN
    );
}
