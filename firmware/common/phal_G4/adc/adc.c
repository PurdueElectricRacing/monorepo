/**
 * @file adc.c
 * @brief G4 ADC driver: continuous circular-DMA sampling by (periph, channel).
 * @author Daniel Proano (dproano@purdue.edu) && Ronak Jain (jain717@purdue.edu)
 */

#include "phal_G4/adc/adc.h"

#include <string.h>

#include "phal_G4/adc/adc_priv.h"
#include "phal_G4/dma/dma.h"

static constexpr uint8_t RANK_UNCONFIGURED = UINT8_MAX;

extern void HardFault_Handler(void);

typedef enum : uint8_t {
    ADC1_IDX,
    ADC2_IDX,
    ADC3_IDX,
    ADC4_IDX,
    ADC_COUNT,
    ADC_NONE = UINT8_MAX,
} adc_idx_t;

static ADC_TypeDef *const ADC_INSTANCES[ADC_COUNT] = {ADC1, ADC2, ADC3, ADC4};

static const PHAL_DMA_Wiring_t *const ADC_DMA_WIRINGS[ADC_COUNT] = {
    &ADC1_DMA_WIRING,
    &ADC2_DMA_WIRING,
    &ADC3_DMA_WIRING,
    &ADC4_DMA_WIRING,
};

static volatile uint16_t g_samples[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_COUNT];
static uint8_t g_rank[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_NUMBER + 1U];
static PHAL_DMA_Handle_t g_dma[ADC_COUNT];
static bool g_initialized;

static adc_idx_t adc_index_of(const ADC_TypeDef *periph) {
    for (adc_idx_t adc = ADC1_IDX; adc < ADC_COUNT; adc++) {
        if (ADC_INSTANCES[adc] == periph) {
            return adc;
        }
    }
    return ADC_NONE;
}

// Configure ADC and DMA before starting conversions
static bool adc_start(adc_idx_t adc, const uint8_t channels[], uint8_t channel_count) {
    ADC_TypeDef *instance = ADC_INSTANCES[adc];
    if (!ADC_PRIV_configure(instance, channels, channel_count)) {
        return false;
    }

    if (!ADC_PRIV_enable(instance)) {
        ADC_PRIV_disable(instance);
        return false;
    }

    PHAL_DMA_Handle_t *dma = &g_dma[adc];
    dma->wiring            = ADC_DMA_WIRINGS[adc];
    dma->params            = (PHAL_DMA_Params_t){
        .mem_addr  = (uint32_t)&g_samples[adc][0],
        .tx_size   = channel_count,
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_CIRCULAR, // wraps around buffer after tx_size transfers
        .mem_inc   = true,              // automatically advance to next memory address
        .tx_isr_en = false,
    };

    // Enable DMA before starting ADC conversions
    if (!PHAL_DMA_init(dma)) {
        ADC_PRIV_disable(instance);
        return false;
    }

    PHAL_DMA_start(dma);

    ADC_PRIV_prepare_transfer(instance);
    ADC_PRIV_start_conversion(instance);
    return true;
}

static void adc_stop(adc_idx_t adc) {
    ADC_PRIV_disable(ADC_INSTANCES[adc]);
    PHAL_DMA_deinit(&g_dma[adc]);
}

// Start all configured ADCs; roll back previously started ADCs on failure
static bool adc_start_all(
    const uint8_t channels[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_COUNT],
    const uint8_t channel_counts[ADC_COUNT]
) {
    bool started[ADC_COUNT] = {false};

    for (adc_idx_t adc = ADC1_IDX; adc < ADC_COUNT; adc++) {
        if (channel_counts[adc] == 0U) {
            continue;
        }

        if (!adc_start(adc, channels[adc], channel_counts[adc])) {
            for (adc_idx_t prev = ADC1_IDX; prev < adc; prev++) {
                if (started[prev]) {
                    adc_stop(prev);
                }
            }
            return false;
        }
        started[adc] = true;
    }
    return true;
}

bool PHAL_ADC_init(const PHAL_ADC_InitConfig_t config[], size_t config_len) {
    if (g_initialized || config == nullptr || config_len == 0U) {
        return false;
    }

    uint8_t channels[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_COUNT] = {0};
    uint8_t channel_counts[ADC_COUNT]                       = {0};
    uint8_t rank_map[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_NUMBER + 1U];
    memset(rank_map, RANK_UNCONFIGURED, sizeof(rank_map));

    for (size_t i = 0U; i < config_len; i++) {
        adc_idx_t adc = adc_index_of(config[i].periph);
        uint8_t ch    = config[i].channel;
        if (adc == ADC_NONE || ch == 0U || ch > PHAL_ADC_MAX_CHANNEL_NUMBER) {
            return false;
        }
        if (rank_map[adc][ch] != RANK_UNCONFIGURED) {
            return false;
        }
        if (channel_counts[adc] >= PHAL_ADC_MAX_CHANNEL_COUNT) {
            return false;
        }

        uint8_t rank        = channel_counts[adc]++;
        channels[adc][rank] = ch;
        rank_map[adc][ch]   = rank;
    }

    if (!adc_start_all(channels, channel_counts)) {
        return false;
    }

    memcpy(g_rank, rank_map, sizeof(g_rank));
    g_initialized = true;
    return true;
}

uint16_t PHAL_ADC_read(const ADC_TypeDef *periph, uint8_t channel) {
    if (!g_initialized) {
        HardFault_Handler();
        return 0U;
    }

    adc_idx_t adc = adc_index_of(periph);
    if (adc == ADC_NONE || channel == 0U || channel > PHAL_ADC_MAX_CHANNEL_NUMBER) {
        HardFault_Handler();
        return 0U;
    }

    uint8_t rank = g_rank[adc][channel];
    if (rank == RANK_UNCONFIGURED) {
        HardFault_Handler();
        return 0U;
    }

    return g_samples[adc][rank];
}
