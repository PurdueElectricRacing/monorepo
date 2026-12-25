#ifndef PHAL_G4_SPI_BAUD_H
#define PHAL_G4_SPI_BAUD_H

#include <stdbool.h>
#include <stdint.h>

/// Largest SPI_CR1.BR value. BR = n divides the bus clock by 2^(n + 1), so 2..256
static constexpr uint32_t PHAL_SPI_BAUD_BR_MAX = 7U;

/// Set br for the fastest SCK at or below data_rate in Hz.
/// Return false and leave br untouched for a zero or unreachable rate.
bool PHAL_SPI_selectBaudRatePrescaler(uint32_t bus_clock_hz, uint32_t data_rate, uint32_t *br);

#endif // PHAL_G4_SPI_BAUD_H
