/**
 * @file adc.h
 * @brief G4 ADC HAL public API implementation.
 * @author Ronak Jain (jain717@purdue.edu)
 * @author Daniel Proano (dproano@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#ifndef PHAL_G4_ADC_H
#define PHAL_G4_ADC_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "stm32g474xx.h"

static constexpr uint8_t PHAL_ADC_MAX_CHANNEL_COUNT  = 16U;
static constexpr uint8_t PHAL_ADC_MAX_CHANNEL_NUMBER = 18U;

typedef struct {
    ADC_TypeDef *periph; // ADC1-ADC4
    uint8_t channel;     // 1-18
} PHAL_ADC_InitConfig_t;

/**
 * @brief Configure requested ADC channels and start continuous circular-DMA sampling.
 *
 * Caller is responsible for configuring the corresponding GPIO pins to analog mode
 * (PHAL_GPIO_INIT_ANALOG) before sampling.
 *
 * @return false if already initialized, config is null/empty, a peripheral or
 *         channel is invalid, an entry is duplicated, an ADC exceeds 16 channels,
 *         or hardware/DMA setup fails
 */
bool PHAL_ADC_init(const PHAL_ADC_InitConfig_t config[], size_t config_len);

/**
 * @brief Latest 12-bit sample (0-4095) for an ADC peripheral and channel
 *
 * Traps (triggers a HardFault) if the driver is uninitialized or if
 * (periph, channel) is invalid or was not configured in PHAL_ADC_init().
 */
uint16_t PHAL_ADC_read(const ADC_TypeDef *periph, uint8_t channel);

#define PHAL_ADC_INIT(adc_periph, adc_channel)                                 \
    {                                                                          \
        .periph  = adc_periph,                                                 \
        .channel = adc_channel,                                                \
    }

#endif // PHAL_G4_ADC_H
