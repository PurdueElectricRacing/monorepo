/**
 * @file adc.c
 * @brief G4 ADC HAL public API implementation.
 * @author Ronak Jain (jain717@purdue.edu)
 * @author Daniel Proano (dproano@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "phal_G4/adc/adc.h"

#include "phal_G4/adc/adc_priv.h"
#include "phal_G4/dma/dma.h"

typedef struct {
    bool configured;
    uint8_t val;
} adc_rank_t;

typedef struct {
    ADC_TypeDef *const periph;
    const PHAL_DMA_Wiring_t *const dma_wiring;
    PHAL_DMA_Handle_t dma;
    volatile uint16_t samples[PHAL_ADC_MAX_CHANNEL_COUNT];
    adc_rank_t rank[PHAL_ADC_MAX_CHANNEL_NUMBER + 1U];
} adc_state_t;

static adc_state_t g_adcs[] = {
    {.periph = ADC1, .dma_wiring = &ADC1_DMA_WIRING},
    {.periph = ADC2, .dma_wiring = &ADC2_DMA_WIRING},
    {.periph = ADC3, .dma_wiring = &ADC3_DMA_WIRING},
    {.periph = ADC4, .dma_wiring = &ADC4_DMA_WIRING},
};

static constexpr size_t ADC_COUNT = sizeof(g_adcs) / sizeof(g_adcs[0]);


/// Return nullptr if not found
static adc_state_t *adc_find(const ADC_TypeDef *periph) {
    for (size_t i = 0U; i < ADC_COUNT; i++) {
        if (g_adcs[i].periph == periph) {
            return &g_adcs[i];
        }
    }
    return nullptr;
}

// Configure ADC and DMA before starting conversions
static bool adc_start(adc_state_t *adc, const uint8_t channels[], uint8_t channel_count) {
    if (!ADC_PRIV_configure(adc->periph, channels, channel_count)) {
        return false;
    }

    if (!ADC_PRIV_enable(adc->periph)) {
        ADC_PRIV_disable(adc->periph);
        return false;
    }

    adc->dma.wiring = adc->dma_wiring;
    adc->dma.params = (PHAL_DMA_Params_t){
        .mem_addr  = (uint32_t)&adc->samples[0],
        .tx_size   = channel_count,
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_CIRCULAR, // wraps around buffer after tx_size transfers
        .mem_inc   = true,              // automatically advance to next memory address
        .tx_isr_en = false,
    };

    // Enable DMA before starting ADC conversions
    if (!PHAL_DMA_init(&adc->dma)) {
        ADC_PRIV_disable(adc->periph);
        return false;
    }

    PHAL_DMA_start(&adc->dma);

    ADC_PRIV_prepare_transfer(adc->periph);
    ADC_PRIV_start_conversion(adc->periph);
    return true;
}

bool PHAL_ADC_init(const PHAL_ADC_InitConfig_t config[], size_t config_len) {
    if (config == nullptr || config_len == 0U) {
        return false;
    }

    uint8_t channels[ADC_COUNT][PHAL_ADC_MAX_CHANNEL_COUNT] = {0};
    uint8_t channel_counts[ADC_COUNT]                       = {0};

    for (size_t i = 0U; i < config_len; i++) {
        adc_state_t *adc = adc_find(config[i].periph);
        uint8_t ch       = config[i].channel;
        if (adc == nullptr || ch == 0U || ch > PHAL_ADC_MAX_CHANNEL_NUMBER) {
            return false;
        }

        size_t idx = (size_t)(adc - g_adcs);
        if (adc->rank[ch].configured || channel_counts[idx] >= PHAL_ADC_MAX_CHANNEL_COUNT) {
            return false;
        }

        uint8_t rank        = channel_counts[idx]++;
        channels[idx][rank] = ch;
        adc->rank[ch]       = (adc_rank_t){ .configured = true, .val = rank };
    }

    for (size_t i = 0U; i < ADC_COUNT; i++) {
        if (channel_counts[i] > 0U && !adc_start(&g_adcs[i], channels[i], channel_counts[i])) {
            return false;
        }
    }

    return true;
}

uint16_t PHAL_ADC_read(const ADC_TypeDef *periph, uint8_t channel) {
    const adc_state_t *adc = adc_find(periph);
    if (adc == nullptr || channel == 0U || channel > PHAL_ADC_MAX_CHANNEL_NUMBER) {
        __builtin_trap();
    }

    adc_rank_t rank = adc->rank[channel];
    if (!rank.configured) {
        __builtin_trap();
    }

    return adc->samples[rank.val];
}
