#include "spi_baud.h"

bool PHAL_SPI_selectBaudRatePrescaler(uint32_t bus_clock_hz, uint32_t data_rate, uint32_t *br) {
    if (data_rate == 0U) {
        return false;
    }

    // Compare by multiplication to avoid accepting an over-limit SCK after truncation.
    for (uint32_t candidate = 0U; candidate <= PHAL_SPI_BAUD_BR_MAX; candidate++) {
        if ((uint64_t)bus_clock_hz <= ((uint64_t)data_rate << (candidate + 1U))) {
            *br = candidate;
            return true;
        }
    }
    return false;
}
