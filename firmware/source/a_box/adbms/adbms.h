/**
 * @file adbms.h
 * @brief Primary logic and interface for ADBMS battery management system driver.
 *
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#ifndef ADBMS_H
#define ADBMS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "adbms6380.h"
#include "adbms_config.h"
#include "can_library/generated/can_types.h"
#include "phal_G4/spi/spi.h"

static_assert(
    ADBMS_CELLS_PER_MODULE <= ADBMS_CHIPS_PER_MODULE * ADBMS6380_CELL_COUNT,
    "cells per module exceed available chip channels"
);
static_assert(
    ADBMS_THERMISTORS_PER_MODULE <= ADBMS_CHIPS_PER_MODULE * ADBMS6380_GPIO_COUNT,
    "thermistors per module exceed available chip GPIOs"
);

/**
 * @brief Top-level ADBMS driver state, device handle, and pack-level statistics.
 */
typedef struct {
    /** Low-level ADBMS6380 daisy-chain device state, SPI buffers, and error flags. */
    adbms6380_t dev;

    /** Minimum cell voltage across all modules (volts). */
    float min_voltage;
    /** Maximum cell voltage across all modules (volts). */
    float max_voltage;
    /** Average cell voltage across all modules (volts). */
    float avg_voltage;
    /** Sum of cell voltages across all modules (volts). */
    float sum_voltage;

    /** Minimum cell thermistor temperature across all modules (Celsius). */
    float min_cell_temp;
    /** Maximum cell thermistor temperature across all modules (Celsius). */
    float max_cell_temp;
    /** Average cell thermistor temperature across all modules (Celsius). */
    float avg_cell_temp;

    /** Minimum onboard PCB temperature across all chips (Celsius). */
    float min_board_temp;
    /** Maximum onboard PCB temperature across all chips (Celsius). */
    float max_board_temp;
    /** Average onboard PCB temperature across all chips (Celsius). */
    float avg_board_temp;

    /** Time captured when entering RECOVERING. */
    uint32_t recover_start_tick_ms;
    /** Current driver state. */
    adbms_state_t state;
    /** Consecutive recovery cycles (sleep-wake retries) without a successful connect. */
    uint8_t recovery_attempts;
    /** true if cell discharge balancing is permitted by higher-level logic. */
    bool is_balancing_enabled;
} adbms_bms_t;

/**
 * @brief Initialize the ADBMS driver instance and underlying ADBMS6380 device chain.
 *
 * Sets the driver state to CONNECTING, clears discharge and error flags,
 * deasserts CS on both SPI ports, and configures the internal SPI TX/RX buffers.
 *
 * @param bms Non-null pointer to driver state to initialize.
 * @param spi_ccw Non-null CCW SPI configuration.
 * @param spi_cw Non-null CW SPI configuration.
 */
void ADBMS_init(adbms_bms_t *bms, SPI_InitConfig_t *spi_ccw, SPI_InitConfig_t *spi_cw);

/**
 * @brief Periodic service routine for connection, measurements, and balancing.
 *
 * @param bms Non-null pointer to driver state.
 * @param min_voltage_for_balance Minimum pack voltage required to allow balancing.
 * @param min_delta_for_balance Voltage delta above minimum to start discharging.
 */
void ADBMS_periodic(adbms_bms_t *bms, float min_voltage_for_balance, float min_delta_for_balance);


/// Get the latest voltage reading (volts) for a specific module and cell
static inline float ADBMS_get_cell_voltage(
    const adbms_bms_t *bms,
    size_t module_idx,
    size_t cell_idx
) {
    size_t chip_idx = (module_idx * ADBMS_CHIPS_PER_MODULE) + (cell_idx / ADBMS6380_CELL_COUNT);
    size_t chan_idx = cell_idx % ADBMS6380_CELL_COUNT;
    return bms->dev.chips[chip_idx].cell_voltages[chan_idx];
}

/// Get the latest cell thermistor temperature (Celsius) for a specific module and cell thermistor
static inline float ADBMS_get_cell_temp(
    const adbms_bms_t *bms,
    size_t module_idx,
    size_t cell_therm_idx
) {
    size_t chip_idx =
        (module_idx * ADBMS_CHIPS_PER_MODULE) + (cell_therm_idx / ADBMS_CELL_THERMS_PER_CHIP);
    size_t chan_idx = cell_therm_idx % ADBMS_CELL_THERMS_PER_CHIP;
    return bms->dev.chips[chip_idx].cell_temps[chan_idx];
}

/// Get the latest onboard PCB temperature (Celsius) for a specific module and board thermistor
static inline float ADBMS_get_board_temp(
    const adbms_bms_t *bms,
    size_t module_idx,
    size_t board_therm_idx
) {
    size_t chip_idx = (module_idx * ADBMS_CHIPS_PER_MODULE) + board_therm_idx;
    return bms->dev.chips[chip_idx].board_temp;
}

/// Check whether a specific cell is currently discharging (balancing)
static inline bool ADBMS_is_cell_discharging(
    const adbms_bms_t *bms,
    size_t module_idx,
    size_t cell_idx
) {
    size_t chip_idx = (module_idx * ADBMS_CHIPS_PER_MODULE) + (cell_idx / ADBMS6380_CELL_COUNT);
    size_t chan_idx = cell_idx % ADBMS6380_CELL_COUNT;
    return bms->dev.chips[chip_idx].is_discharging[chan_idx];
}

/// Get the minimum cell voltage across all modules in volts
static inline float ADBMS_get_min_voltage(const adbms_bms_t *bms) {
    return bms->min_voltage;
}

/// Get the maximum cell voltage across all modules in volts
static inline float ADBMS_get_max_voltage(const adbms_bms_t *bms) {
    return bms->max_voltage;
}

/// Get the average cell voltage across all modules in volts
static inline float ADBMS_get_avg_voltage(const adbms_bms_t *bms) {
    return bms->avg_voltage;
}

/// Get the sum of all cell voltages across all modules in volts
static inline float ADBMS_get_sum_voltage(const adbms_bms_t *bms) {
    return bms->sum_voltage;
}

/// Get the minimum cell thermistor temperature across all modules in Celsius
static inline float ADBMS_get_min_cell_temp(const adbms_bms_t *bms) {
    return bms->min_cell_temp;
}

/// Get the maximum cell thermistor temperature across all modules in Celsius
static inline float ADBMS_get_max_cell_temp(const adbms_bms_t *bms) {
    return bms->max_cell_temp;
}

/// Get the average cell thermistor temperature across all modules in Celsius
static inline float ADBMS_get_avg_cell_temp(const adbms_bms_t *bms) {
    return bms->avg_cell_temp;
}

/// Get the minimum onboard PCB temperature across all chips in Celsius
static inline float ADBMS_get_min_board_temp(const adbms_bms_t *bms) {
    return bms->min_board_temp;
}

/// Get the maximum onboard PCB temperature across all chips in Celsius
static inline float ADBMS_get_max_board_temp(const adbms_bms_t *bms) {
    return bms->max_board_temp;
}

/// Get the average onboard PCB temperature across all chips in Celsius
static inline float ADBMS_get_avg_board_temp(const adbms_bms_t *bms) {
    return bms->avg_board_temp;
}

/// Check whether a cell voltage read command failed PEC
static inline bool ADBMS_get_cell_voltage_pec_err(const adbms_bms_t *bms, size_t cmd_idx) {
    return bms->dev.err_cell_voltage_pecs[cmd_idx];
}

/// Check whether a GPIO voltage read command failed PEC
static inline bool ADBMS_get_gpio_voltage_pec_err(const adbms_bms_t *bms, size_t cmd_idx) {
    return bms->dev.err_gpio_voltage_pecs[cmd_idx];
}

/// Check whether an isoSPI harness break is currently detected
static inline bool ADBMS_is_break_detected(const adbms_bms_t *bms) {
    return bms->dev.ccw_chip_count < ADBMS_CHIP_COUNT;
}

/// Get the broken isoSPI link index (0..ADBMS_CHIP_COUNT or ADBMS6380_NO_BREAK_INDEX when no break)
static inline uint8_t ADBMS_get_break_index(const adbms_bms_t *bms) {
    return ADBMS_is_break_detected(bms) ? bms->dev.ccw_chip_count : ADBMS6380_NO_BREAK_INDEX;
}

/// Check whether all chips in a specific battery module are reachable from CCW or CW
static inline bool ADBMS_is_module_reachable(const adbms_bms_t *bms, size_t module_idx) {
    size_t base_chip_idx = module_idx * ADBMS_CHIPS_PER_MODULE;
    for (size_t i = 0U; i < ADBMS_CHIPS_PER_MODULE; i++) {
        size_t chip_idx = base_chip_idx + i;
        bool on_ccw     = chip_idx < bms->dev.ccw_chip_count;
        bool on_cw      = chip_idx >= (ADBMS_CHIP_COUNT - bms->dev.cw_chip_count);
        if (!on_ccw && !on_cw) {
            return false;
        }
    }
    return true;
}

/// Get the current ADBMS driver state
static inline adbms_state_t ADBMS_get_state(const adbms_bms_t *bms) {
    return bms->state;
}

/// Check whether cell discharge balancing is currently enabled
static inline bool ADBMS_is_balancing_enabled(const adbms_bms_t *bms) {
    return bms->is_balancing_enabled;
}

/// Enable or disable cell discharge balancing
static inline void ADBMS_set_balancing_enabled(adbms_bms_t *bms, bool enabled) {
#if ADBMS_BENCHTOP_MODE
    (void)enabled;
    bms->is_balancing_enabled = false;
#else
    bms->is_balancing_enabled = enabled;
#endif
}

#endif // ADBMS_H
